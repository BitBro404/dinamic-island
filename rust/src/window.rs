//! Ventana de la isla y gestión de monitores. La geometría pura vive en `ui::dock`.
//!
//! T3 crea una ventana por monitor, aplica el backend elegido y cablea tick, señales de sesión,
//! hover, rueda y gestos. T4 añade el lenguaje visual: CSS, píldora, burbujas y Cairo.

use crate::config::{Config, Dock};
use crate::core::CoreState;
use crate::events::{Action, EventSink, Notice};
use crate::fmt::fmt_secs;
use crate::panel::ui::Panel;
use crate::panel::{
    collapse_page, live_ctx, panel_height, panel_width, read_battery, scroll_delta, stack_request, tap_page, Cmd,
};
use crate::platform::audio::step_argv;
use crate::services::audiowatch::Meter;
use crate::services::notifyd;
use crate::services::runtime::{run_bg, volume_backend, Runtime};
use crate::session::{self, LockEffect, LockGuard};
use crate::ui::anim::Spring;
use crate::ui::bubbles::{activities, bubble_rects, bubble_slots, Activity};
use crate::ui::font;
use crate::ui::dock::{
    dock_xy, drop_position, layer_layout, nearest_edge, x11_origin, LayerLayout, DRAG_MIN,
};
use crate::ui::paint::{pad_for, paint, Scene};
use crate::ui::pill::{pick_pill, PillState};
use crate::ui::pill_view::{IdleSpec, NoteSpec, PillView};
use crate::ui::skins::{self, skin_for, tinted, weather_tint, Rgb};
use crate::ui::style;
use crate::ui::tab::tab_shows;
use crate::ui::view::{fit, frame_size};
use gtk::gio::{self, DBusCallFlags};
use gtk::glib::{self, ToVariant};
use gtk::prelude::*;
use gtk::{gdk, Application, Window, WindowType};
use gtk_layer_shell::LayerShell;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

const SHELL_BUS: &str = "io.github.bitbro404.IslaDinamica.Shell";
const SHELL_PATH: &str = "/io/github/bitbro404/IslaDinamica/Shell";

/// Un movimiento menor que 8 px es un clic, no un arrastre.
pub fn is_drag(dx: f64, dy: f64) -> bool {
    dx.hypot(dy) >= DRAG_MIN
}

/// Justo después de soltar un arrastre (0,3 s) no se abre página.
pub fn is_tap(dx: f64, dy: f64, ahora: f64, fin_arrastre: f64) -> bool {
    !is_drag(dx, dy) && ahora - fin_arrastre >= 0.3
}

/// Escape con la isla abierta: cierra, salvo si se está escribiendo algo (entonces primero se borra).
pub fn escape_closes(open: bool, typed: Option<&str>) -> bool {
    open && typed.is_none_or(str::is_empty)
}

/// Retraso para cerrar al salir: página cambiada hace poco, confirmación pendiente o escribiendo.
/// `inicio`, `home` y el resto de páginas usan los valores del original.
pub fn leave_delay(nav_age: f64, waiting: bool, typing: bool, page: &str) -> u32 {
    if nav_age < 1.5 || waiting || typing {
        8000
    } else if page == "home" {
        1000
    } else {
        3000
    }
}

/// Cambios necesarios para que las ventanas sigan a los monitores conectados.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorChange {
    Add(u32, bool),
    Remove(u32),
}

pub fn sync_monitors(existing: &[u32], available: &[u32], locked: bool) -> Vec<MonitorChange> {
    let mut out = Vec::new();
    for id in available {
        if !existing.contains(id) {
            out.push(MonitorChange::Add(*id, locked));
        }
    }
    for id in existing {
        if !available.contains(id) {
            out.push(MonitorChange::Remove(*id));
        }
    }
    out
}

static INICIO: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// Segundos monótonos desde el arranque, como `time.monotonic()` del original.
fn ahora() -> f64 {
    INICIO.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// Cómo se mantiene la ventana encima de todo en cada backend.
struct Placement {
    backend: &'static str,
    layout: Option<LayerLayout>,
    bus: Option<gio::DBusConnection>,
}

impl Placement {
    fn new(win: &Window, monitor: &gdk::Monitor, backend: &'static str) -> Self {
        match backend {
            "layer-shell" => {
                win.init_layer_shell();
                win.set_namespace("isla-dinamica");
                win.set_monitor(monitor);
                win.set_layer(gtk_layer_shell::Layer::Overlay);
                // -1: pegada al borde aunque haya una barra del escritorio ahí
                win.set_exclusive_zone(-1);
                win.set_keyboard_mode(gtk_layer_shell::KeyboardMode::OnDemand);
                Self {
                    backend,
                    layout: None,
                    bus: None,
                }
            }
            "x11" => {
                win.set_type_hint(gdk::WindowTypeHint::Dock);
                win.set_keep_above(true);
                win.stick();
                win.set_skip_taskbar_hint(true);
                win.set_skip_pager_hint(true);
                win.set_accept_focus(true);
                win.set_resizable(false);
                Self {
                    backend,
                    layout: None,
                    bus: None,
                }
            }
            "gnome-shell" => {
                win.set_skip_taskbar_hint(true);
                let bus = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>).ok();
                Self {
                    backend,
                    layout: None,
                    bus,
                }
            }
            _ => {
                win.set_keep_above(true);
                win.set_skip_taskbar_hint(true);
                Self {
                    backend: "toplevel",
                    layout: None,
                    bus: None,
                }
            }
        }
    }

    fn reset(&mut self) {
        self.layout = None;
    }

    // Mismos parámetros que `Placement.apply` del original; agruparlos añadiría una capa sin valor.
    #[allow(clippy::too_many_arguments)]
    fn apply(
        &mut self,
        win: &Window,
        monitor: &gdk::Monitor,
        edge: Option<&str>,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        mw: f64,
        mh: f64,
    ) {
        match self.backend {
            "layer-shell" => {
                // GTK no encoge una ventana por sí sola: al plegar el panel hay que pedirlo.
                win.resize(w, h);
                let layout = layer_layout(edge, x as f64, y as f64, w as f64, h as f64, mw, mh);
                if self.layout.as_ref() == Some(&layout) {
                    return;
                }
                if self.layout.as_ref().map(|l| &l.anchors) != Some(&layout.anchors) {
                    for (nombre, e) in [
                        ("top", gtk_layer_shell::Edge::Top),
                        ("bottom", gtk_layer_shell::Edge::Bottom),
                        ("left", gtk_layer_shell::Edge::Left),
                        ("right", gtk_layer_shell::Edge::Right),
                    ] {
                        win.set_anchor(e, layout.anchors.iter().any(|a| a == nombre));
                    }
                }
                for (e, m) in [
                    (gtk_layer_shell::Edge::Top, layout.margins[0]),
                    (gtk_layer_shell::Edge::Right, layout.margins[1]),
                    (gtk_layer_shell::Edge::Bottom, layout.margins[2]),
                    (gtk_layer_shell::Edge::Left, layout.margins[3]),
                ] {
                    win.set_layer_shell_margin(e, m);
                }
                self.layout = Some(layout);
            }
            "x11" => {
                let g = monitor.geometry();
                let (gx, gy) = x11_origin(x, y, (g.x(), g.y()));
                win.move_(gx, gy);
                win.resize(w, h);
            }
            "gnome-shell" => {
                let g = monitor.geometry();
                let (gx, gy) = x11_origin(x, y, (g.x(), g.y()));
                if let Some(bus) = &self.bus {
                    bus.call(
                        Some(SHELL_BUS),
                        SHELL_PATH,
                        SHELL_BUS,
                        "Place",
                        Some(&(gx, gy, w, h).to_variant()),
                        None,
                        DBusCallFlags::NONE,
                        500,
                        None::<&gio::Cancellable>,
                        |_| {},
                    );
                }
                win.resize(w, h);
            }
            _ => win.resize(w, h),
        }
    }

    fn focus(&self, win: &Window) {
        if matches!(self.backend, "x11" | "toplevel") {
            if let Some(gw) = win.window() {
                gw.focus(0);
            }
        }
    }
}

/// Lo que la ventana pide al resto del programa.
pub enum Ui {
    /// Volver a decidir qué se muestra (cambió el ratón, la página o el arrastre).
    Refresh,
    CloseCard,
    DismissAlert,
    CardClick,
    /// Botón del panel o del vistazo de la música.
    Cmd(Cmd),
    /// Se soltó en otro borde: guardarlo y recolocar las demás pantallas.
    Docked,
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    start: (f64, f64),
    moving: bool,
    off: (f64, f64),
    c: (f64, f64),
}

struct State {
    placement: Placement,
    spring: Spring,
    animating: bool,
    view_name: String,
    /// Vista que entra cuando la isla ya casi tiene su tamaño.
    pending: Option<String>,
    pad: (i32, i32, i32, i32),
    bubbles: Vec<Activity>,
    /// Posición pedida por última vez y la que el compositor ya aplicó.
    last_xy: (i32, i32),
    applied: (i32, i32),
    drag: Option<Drag>,
    polling: bool,
    hover_src: Option<glib::SourceId>,
    inside: bool,
    hover: bool,
    /// Ratón sobre una tarjeta de aviso: no se cierra.
    card_hold: bool,
    /// Ratón sobre la burbuja de la música: título y controles.
    peek: bool,
    nav_t: f64,
    last_drag_end: f64,
    unread: bool,
    tint: Option<Rgb>,
    /// Color y brillo del borde con la música, y el último brillo dibujado.
    glow: (Rgb, f64),
    glow_drawn: f64,
    glow_src: Option<glib::SourceId>,
}

type Emit = Rc<dyn Fn(Ui)>;

struct Inner {
    win: Window,
    monitor: gdk::Monitor,
    dock: Rc<RefCell<Dock>>,
    view: PillView,
    panel: Panel,
    gesture: gtk::GestureDrag,
    /// Último valor de `core.recording()`: al plegar, el panel vuelve a Grabación.
    recording: Cell<bool>,
    vertical: Cell<bool>,
    state: RefCell<State>,
    emit: RefCell<Emit>,
}

#[derive(Clone)]
pub struct IslandWindow {
    inner: Rc<Inner>,
}

impl IslandWindow {
    pub fn new(
        app: &Application,
        monitor: &gdk::Monitor,
        backend: &'static str,
        dock: Rc<RefCell<Dock>>,
        hidden: bool,
    ) -> Self {
        let win = Window::new(WindowType::Toplevel);
        app.add_window(&win);
        win.set_title("Isla dinámica");
        win.set_decorated(false);
        win.set_app_paintable(true);
        if let Some(visual) = WidgetExt::screen(&win).and_then(|s| s.rgba_visual()) {
            win.set_visual(Some(&visual));
        }
        win.set_widget_name("isla");
        win.add_events(
            gdk::EventMask::ENTER_NOTIFY_MASK
                | gdk::EventMask::LEAVE_NOTIFY_MASK
                | gdk::EventMask::BUTTON_PRESS_MASK
                | gdk::EventMask::KEY_PRESS_MASK,
        );
        let view = PillView::new();
        view.root.add_events(
            gdk::EventMask::SCROLL_MASK
                | gdk::EventMask::BUTTON_PRESS_MASK
                | gdk::EventMask::BUTTON_RELEASE_MASK
                | gdk::EventMask::BUTTON1_MOTION_MASK,
        );
        let panel = Panel::new();
        view.stack.add_named(&panel.root, "panel");
        win.add(&view.root);
        // Como el `show_all()` del original: `show()` de la ventana no muestra a los hijos.
        view.root.show_all();
        // Arrastre en fase de captura sobre la ventana: ve el clic antes que cualquier hijo.
        let gesture = gtk::GestureDrag::new(&win);
        gesture.set_button(1);
        gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
        let inner = Rc::new(Inner {
            win: win.clone(),
            monitor: monitor.clone(),
            dock,
            view,
            panel,
            gesture,
            recording: Cell::new(false),
            vertical: Cell::new(false),
            state: RefCell::new(State {
                placement: Placement::new(&win, monitor, backend),
                spring: Spring::new(130, style::size().h),
                animating: false,
                view_name: "compact".into(),
                pending: None,
                pad: (0, 0, 0, 0),
                bubbles: Vec::new(),
                last_xy: (0, 0),
                applied: (0, 0),
                drag: None,
                polling: false,
                hover_src: None,
                inside: false,
                hover: false,
                card_hold: false,
                peek: false,
                nav_t: -10.0,
                last_drag_end: -10.0,
                unread: false,
                tint: None,
                glow: ((0.0, 0.0, 0.0), 0.0),
                glow_drawn: 0.0,
                glow_src: None,
            }),
            emit: RefCell::new(Rc::new(|_| {})),
        });
        Self::connect(&inner);
        let w = Self { inner };
        w.show_view("compact", (130, style::size().h));
        if hidden {
            w.hide();
        } else {
            w.show();
        }
        w
    }

    /// Señales de GTK. Referencias débiles: los cierres viven dentro de la propia ventana.
    fn connect(inner: &Rc<Inner>) {
        macro_rules! con {
            (|$i:ident $(, $a:pat_param)*| $cuerpo:expr, $si_no:expr) => {{
                let weak = Rc::downgrade(inner);
                move |$($a),*| {
                    let Some($i) = weak.upgrade() else { return $si_no };
                    $cuerpo
                }
            }};
        }
        use glib::Propagation::{Proceed, Stop};
        let win = &inner.win;
        win.connect_draw(con!(|i, w, cr| {
            i.draw(w, cr);
            Proceed
        }, Proceed));
        win.connect_realize(con!(|i, w| {
            if let Some(clock) = w.frame_clock() {
                clock.connect_after_paint(con_after(&i));
            }
        }, ()));
        win.connect_button_press_event(con!(|i, w, _| {
            i.state.borrow().placement.focus(w);
            Proceed
        }, Proceed));
        win.connect_enter_notify_event(con!(|i, _, e| {
            if e.detail() != gdk::NotifyType::Inferior {
                Inner::enter(&i);
            }
            Proceed
        }, Proceed));
        win.connect_leave_notify_event(con!(|i, _, e| {
            if e.detail() != gdk::NotifyType::Inferior {
                Inner::leave(&i);
            }
            Proceed
        }, Proceed));
        // un campo activado por código (clave del Wi-Fi, recordatorios) también necesita el teclado
        win.connect_set_focus(con!(|i, _, w| {
            if w.is_some_and(|w| w.is::<gtk::Entry>()) {
                Inner::ask_keyboard(&i);
            }
        }, ()));
        // escribir mantiene abierto el panel; al pasar a otra ventana, se cierra
        win.connect_focus_out_event(con!(|i, _, _| {
            let fuera = { let s = i.state.borrow(); s.hover && !s.inside };
            if fuera {
                Inner::leave(&i);
            }
            Proceed
        }, Proceed));
        win.connect_key_press_event(con!(|i, _, e| {
            if e.keyval() != gdk::keys::constants::Escape || !i.state.borrow().hover {
                return Proceed;
            }
            let entry = i.win.focused_widget().and_then(|w| w.downcast::<gtk::Entry>().ok()).filter(|w| w.has_focus());
            let typed = entry.as_ref().map(|w| w.text().to_string());
            if escape_closes(true, typed.as_deref()) {
                i.set_hover(false);
            } else if let Some(w) = entry {
                w.set_text("");
            }
            Stop
        }, Proceed));
        inner.view.root.connect_scroll_event(con!(|i, _, e| {
            let dir = match e.direction() {
                gdk::ScrollDirection::Up => 1,
                gdk::ScrollDirection::Down => -1,
                _ => return Proceed,
            };
            let vista = i.state.borrow().view_name.clone();
            match scroll_delta(&vista, dir) {
                Some(delta) => {
                    run_bg(step_argv(volume_backend(), delta));
                    Stop
                }
                None => Proceed,
            }
        }, Proceed));
        inner.gesture.connect_drag_begin(con!(|i, g, _, _| {
            // un campo de texto se queda con el clic: sin esto la ventana nunca pide el teclado
            let mut ev = g.last_event(None);
            if ev.as_mut().and_then(|e| gtk::event_widget(e)).is_some_and(|w| w.is::<gtk::Entry>()) {
                Inner::ask_keyboard(&i);
            }
            Inner::press(&i);
        }, ()));
        inner
            .gesture
            .connect_drag_end(con!(|i, _, dx, dy| Inner::drag_end(&i, dx, dy), ()));
        inner.view.on_close(con!(|i| i.send(Ui::CloseCard), ()));
        inner.view.on_ok(con!(|i| i.send(Ui::DismissAlert), ()));
        inner.view.on_media(con!(|i, cmd| match cmd {
            "Open" => i.open("home"),
            _ => i.send(Ui::Cmd(Cmd::Media(cmd))),
        }, ()));
        inner.panel.on_cmd(con!(|i, cmd| match cmd {
            Cmd::Go(page) => i.open(page),
            Cmd::PrOpen(repo, num) => {
                i.open("pr");
                i.send(Ui::Cmd(Cmd::PrOpen(repo, num)));
            }
            Cmd::RepoOpen(path) => {
                i.open("repo");
                i.send(Ui::Cmd(Cmd::RepoOpen(path)));
            }
            _ => {
                if cmd.closes() {
                    i.set_hover(false);
                }
                i.send(Ui::Cmd(cmd));
            }
        }, ()));
    }

    pub fn on_ui(&self, cb: impl Fn(Ui) + 'static) {
        *self.inner.emit.borrow_mut() = Rc::new(cb);
    }

    /// Cambia de vista con crossfade y lanza el resorte hacia el nuevo tamaño (`_show`).
    pub fn show_view(&self, name: &str, base: (i32, i32)) {
        let i = &self.inner;
        let edge = i.edge();
        let mut s = i.state.borrow_mut();
        let pad = pad_for(&edge, name, skins::current().floating);
        let movido = pad != s.pad;
        if movido {
            s.pad = pad;
            s.placement.reset();
            i.view.set_pad(pad);
        }
        let (w, h) = if name == "tab" {
            // las burbujas cuelgan de la pestaña hacia dentro, en el estilo elegido
            let (len, thick) = (style::size().tab_len as f64, style::size().tab_thick as f64);
            let (w, h) = crate::ui::tabbub::size(crate::ui::tabbub::current(), &edge, len, thick, &s.bubbles);
            (w.ceil() as i32, h.ceil() as i32)
        } else {
            frame_size(name, base, i.vertical.get(), s.bubbles.len())
        };
        if s.view_name != name {
            let grow = h as f64 > s.spring.cur[1] + 4.0 || w as f64 > s.spring.cur[0] + 40.0;
            if grow {
                s.pending = Some(name.into());
            } else {
                s.pending = None;
                i.view.show(name);
            }
            s.view_name = name.into();
        }
        let cambia = s.spring.target != [w, h];
        s.spring.kick_to((w, h));
        drop(s);
        i.win.queue_draw();
        if cambia || movido {
            Inner::kick(i);
        }
    }

    /// Decide qué mostrar con el estado compartido (`refresh` de `window.py`).
    pub fn update(&self, core: &mut CoreState) {
        let i = &self.inner;
        let (now, wall) = (
            Instant::now(),
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs_f64(),
        );
        let moving = i.moving();
        if !moving {
            i.set_vertical(matches!(i.dock.borrow().edge.as_str(), "left" | "right"));
        }
        i.recording.set(core.recording());
        let timer_left = core.timer_remaining(now);
        let acts = activities(core, wall, timer_left);
        let cat = core.event().and_then(|e| e.cat);
        let is_card = core.event().is_some_and(|e| e.kind == "card");
        let media = core.services.media.clone();
        let playing = media.as_ref().is_some_and(|m| m.playing);
        let (hover, hold, peek) = {
            let mut s = i.state.borrow_mut();
            s.card_hold &= is_card;
            s.unread = core.unread() > 0;
            let color = core.services.art_color;
            s.tint = if playing && core.services.art.is_some() {
                Some(color)
            } else {
                core.services
                    .weather
                    .as_ref()
                    .filter(|_| core.is_feature("weather"))
                    .and_then(|w| weather_tint(&w.kind))
            };
            s.glow.0 = color;
            s.peek &= media.is_some();
            (s.hover, s.card_hold, s.peek)
        };
        let kind = pick_pill(&PillState {
            alert: core.alert_until().is_some(),
            card_hold: hold,
            hover,
            event: core.event().is_some(),
            playing,
            peek,
            call: acts.iter().any(|a| a.key == "call"),
            tab: core.is_feature("tab_hide") && !moving,
            event_tab: tab_shows(cat),
            ..Default::default()
        });
        let hm = crate::fmt::hm(wall, core.clock24());
        if kind != "idle" {
            // fuera del reposo no hay burbujas
            i.view.bubbles.set_activities(&[], None);
            i.state.borrow_mut().bubbles.clear();
        }
        match kind {
            "alert" => {
                i.view
                    .alert(&format!("Temporizador de {}", fmt_secs(core.timer_total())));
                self.show_view("alert", (font::grown(360), font::grown(64)));
            }
            "expanded" => {
                let bateria = read_battery(std::path::Path::new("/sys/class/power_supply"));
                i.panel.render(&live_ctx(core, wall, bateria));
                let s = &core.services;
                i.panel.home.set_art(s.art.as_ref(), s.art_color);
                i.panel.home.set_quick(&s.quick);
                let ancho = panel_width(i.panel.root.preferred_width().0);
                let alto = i.view.natural_height("panel", ancho);
                self.show_view("panel", (ancho, panel_height(alto, i.monitor.geometry().height())));
            }
            "event" | "card_hold" => {
                if hold {
                    core.hold_event(now, 3.0); // sigue abierta mientras el ratón esté encima
                }
                if let Some(ev) = core.event() {
                    self.show_event(ev, &hm, hold);
                }
            }
            "media" => self.show_media(core),
            "tab" => {
                let (l, t) = (style::size().tab_len, style::size().tab_thick);
                let size = if i.vertical.get() { (t, l) } else { (l, t) };
                // las mismas burbujas que en reposo; las pinta Cairo colgando de la pestaña
                let slots = bubble_slots(&acts, &BTreeSet::new(), style::BUB_MAX, core.is_feature("bub_more"));
                i.view.bubbles.set_activities(&[], None);
                i.view.set_tab_size(size.0, size.1);
                i.state.borrow_mut().bubbles = slots;
                self.show_view("tab", size);
            }
            _ => self.show_idle(core, wall, hm, &acts),
        }
        i.panel.home.spectrum.set_playing(kind == "expanded" && playing);
        let compacta = i.state.borrow().view_name == "compact";
        let brilla = playing && compacta && core.meter.live().levels.is_some();
        Inner::set_glow(i, brilla.then(|| core.meter.clone()));
        i.place();
    }

    fn show_idle(&self, core: &CoreState, wall: f64, time: String, acts: &[Activity]) {
        let i = &self.inner;
        let p = &core.services.privacy;
        let weather = core.services.weather.as_ref();
        i.view.idle(&IdleSpec {
            time,
            date: crate::fmt::fecha_corta(wall),
            weather: weather
                .filter(|_| core.is_feature("weather"))
                .map(|w| (w.kind.clone(), w.temp)),
            unread: core.unread() > 0,
            dots: (
                !p.cam.is_empty(),
                !p.mic.is_empty(),
                !core.dev_items().is_empty(),
            ),
        });
        let slots = bubble_slots(
            acts,
            &BTreeSet::new(),
            style::BUB_MAX,
            core.is_feature("bub_more"),
        );
        i.view.bubbles.set_activities(&slots, core.services.art.as_ref());
        i.state.borrow_mut().bubbles = slots;
        let base = if i.vertical.get() {
            let alto = i.view.natural_height("compact", style::size().side);
            (style::size().side, alto)
        } else {
            (i.view.natural_width("compact"), style::size().h)
        };
        self.show_view("compact", base);
    }

    /// Título y controles de la música al pasar el ratón por su burbuja.
    fn show_media(&self, core: &CoreState) {
        let i = &self.inner;
        let Some(m) = &core.services.media else { return };
        i.view.media(m, core.services.art.as_ref());
        if i.state.borrow().view_name == "media" {
            return;
        }
        // nunca menor que la isla con sus burbujas: el ratón debe quedar dentro
        let [w, h] = i.state.borrow().spring.target;
        let base = if i.vertical.get() {
            let w = font::grown(200);
            (w, h.max(i.view.natural_height("media", w)))
        } else {
            let w = w.max(font::grown(360));
            (w, i.view.natural_height("media", w))
        };
        self.show_view("media", base);
    }

    fn show_event(&self, ev: &Notice, time: &str, hold: bool) {
        let view = &self.inner.view;
        if ev.kind == "card" {
            view.card(ev, time, hold);
            self.show_view("card", (style::size().card, view.natural_height("card", style::size().card)));
            return;
        }
        let mut note = NoteSpec {
            time: time.into(),
            icon: ev.icon.clone().unwrap_or_default(),
            accent: ev.accent.clone(),
            text: ev.text.clone().unwrap_or_default(),
            right: ev.right.clone().unwrap_or_default(),
            right_accent: ev.right_accent.clone(),
            level: None,
        };
        let (mut lo, mut hi) = (200, 400);
        if ev.kind == "volume" {
            let (v, muted) = (ev.value.unwrap_or(0.0), ev.muted == Some(true));
            note.icon = match v {
                _ if muted || v == 0.0 => "audio-volume-muted-symbolic",
                _ if v < 0.34 => "audio-volume-low-symbolic",
                _ if v < 0.67 => "audio-volume-medium-symbolic",
                _ => "audio-volume-high-symbolic",
            }
            .into();
            note.level = Some(if muted { 0.0 } else { v });
            note.right = if muted {
                "Silencio".into()
            } else {
                format!("{:.0}%", v * 100.0)
            };
            (lo, hi) = (330, 330);
        }
        view.note(&note);
        self.show_view("note", (fit(view.natural_width("note"), font::grown(lo), font::grown(hi)), style::size().h));
    }

    pub fn hide(&self) {
        self.inner.win.hide();
    }

    /// Geometría de su pantalla como «x,y WxH».
    pub fn geom(&self) -> String {
        let g = self.inner.monitor.geometry();
        format!("{},{} {}x{}", g.x(), g.y(), g.width(), g.height())
    }

    pub fn show(&self) {
        self.inner.place();
        self.inner.win.show();
    }
}

fn con_after(i: &Rc<Inner>) -> impl Fn(&gdk::FrameClock) {
    let weak = Rc::downgrade(i);
    move |_| {
        if let Some(i) = weak.upgrade() {
            let mut s = i.state.borrow_mut();
            s.applied = s.last_xy;
        }
    }
}

impl Inner {
    fn send(&self, ui: Ui) {
        let f = self.emit.borrow().clone();
        f(ui);
    }

    fn mon_size(&self) -> (f64, f64) {
        let g = self.monitor.geometry();
        (g.width() as f64, g.height() as f64)
    }

    fn moving(&self) -> bool {
        self.state.borrow().drag.is_some_and(|d| d.moving)
    }

    /// Borde del que nace la muesca; mientras se arrastra, el más cercano.
    fn edge(&self) -> String {
        let (mw, mh) = self.mon_size();
        match self.state.borrow().drag {
            Some(d) if d.moving => nearest_edge(d.c.0, d.c.1, mw, mh).into(),
            _ => self.dock.borrow().edge.clone(),
        }
    }

    fn set_vertical(&self, v: bool) {
        self.vertical.set(v);
        self.view.set_vertical(v);
    }

    /// ¿Se está escribiendo en algún campo? Entonces ni se cierra ni se arrastra.
    fn typing(&self) -> bool {
        self.win
            .focused_widget()
            .is_some_and(|w| w.is::<gtk::Entry>() && w.has_focus())
    }

    /// Ratón relativo a la ventana (en Wayland no hay coordenadas globales) y si el botón sigue pulsado.
    fn pointer(&self) -> Option<(f64, f64, bool)> {
        let dev = self.win.display().default_seat()?.pointer()?;
        let (_, x, y, mask) = self.win.window()?.device_position(&dev);
        let pulsado = mask.contains(gdk::ModifierType::BUTTON1_MASK);
        Some((x as f64, y as f64, pulsado))
    }

    fn draw(&self, w: &Window, cr: &gtk::cairo::Context) {
        let edge = self.edge();
        let moving = self.moving();
        let s = self.state.borrow();
        let skin = tinted(skins::current(), s.tint);
        paint(
            cr,
            &Scene {
                size: (w.allocated_width() as f64, w.allocated_height() as f64),
                pad: s.pad,
                view: &s.view_name,
                edge: if moving { None } else { Some(&edge) },
                vertical: self.vertical.get(),
                bubbles: &s.bubbles,
                skin: &skin,
                card_rgb: *self.view.card_rgb.borrow(),
                unread: s.unread,
                glow: s.glow,
            },
        );
    }

    /// Resorte de 16 ms: se apaga solo al asentarse, para no gastar CPU en reposo.
    fn kick(me: &Rc<Self>) {
        if std::mem::replace(&mut me.state.borrow_mut().animating, true) {
            return;
        }
        let weak = Rc::downgrade(me);
        glib::timeout_add_local(Duration::from_millis(16), move || {
            let Some(i) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let mut s = i.state.borrow_mut();
            let siguen = s.spring.step();
            let (cur, target) = (s.spring.cur, s.spring.target);
            let casi = (0..2).all(|k| cur[k] >= target[k] as f64 * 0.8);
            let entra = if !siguen || casi { s.pending.take() } else { None };
            s.animating = siguen;
            drop(s);
            if let Some(name) = entra {
                i.view.show(&name);
            }
            i.place();
            i.win.queue_draw();
            if siguen {
                glib::ControlFlow::Continue
            } else {
                glib::ControlFlow::Break
            }
        });
    }

    /// Coloca la ventana según el borde guardado o el punto de arrastre, con su tamaño actual.
    fn place(&self) {
        let (mw, mh) = self.mon_size();
        let mut s = self.state.borrow_mut();
        let (w, h) = s.spring.size();
        let (sw, sh) = stack_request(&s.view_name, (w, h), self.vertical.get(), s.bubbles.len());
        self.view.stack.set_size_request(sw, sh);
        let dock = self.dock.borrow();
        let center = s.drag.filter(|d| d.moving).map(|d| d.c);
        let edge = center.is_none().then_some(dock.edge.as_str());
        let (x, y) = dock_xy(edge, Some(dock.pos), w as f64, h as f64, mw, mh, 0.0, center);
        let (pl, pt, pr, pb) = s.pad;
        let (ww, hh) = (w + pl + pr, h + pt + pb);
        let dentro = |v: f64, pad: i32, max: f64| {
            (v.round() - pad as f64).min(max).max(0.0) as i32
        };
        let x = dentro(x + s.spring.poff[0], pl, mw - ww as f64);
        let y = dentro(y + s.spring.poff[1], pt, mh - hh as f64);
        s.last_xy = (x, y);
        s.placement
            .apply(&self.win, &self.monitor, edge, x, y, ww, hh, mw, mh);
    }

    /// Índice de la burbuja bajo el ratón, o `None` (sobre la píldora).
    fn bubble_at(&self) -> Option<usize> {
        let (x, y, _) = self.pointer()?;
        let s = self.state.borrow();
        if !matches!(s.view_name.as_str(), "compact" | "tab") {
            return None;
        }
        let (size, gap) = (style::size().bub as f64, style::size().gap as f64);
        let (x, y) = (x - s.pad.0 as f64, y - s.pad.1 as f64);
        let [w, h] = s.spring.cur;
        if s.view_name == "tab" {
            let (len, thick) = (style::size().tab_len as f64, style::size().tab_thick as f64);
            let (_, rects) = crate::ui::tabbub::place(crate::ui::tabbub::current(), &self.edge(), w, h, len, thick, &s.bubbles);
            // los puntos (E) son diminutos: se acepta un margen alrededor
            return rects.iter().position(|(bx, by, bw, bh)| (bx - 3.0..=bx + bw + 3.0).contains(&x) && (by - 3.0..=by + bh + 3.0).contains(&y));
        }
        bubble_rects(s.bubbles.len(), w, h, self.vertical.get(), size, gap)
            .into_iter()
            .position(|(bx, by)| {
                (bx - gap / 2.0..=bx + size + gap / 2.0).contains(&x)
                    && (by - gap / 2.0..=by + size + gap / 2.0).contains(&y)
            })
    }

    /// Brillo del borde al ritmo de la música; `None` lo apaga. Solo redibuja si se nota.
    fn set_glow(me: &Rc<Self>, meter: Option<Arc<Meter>>) {
        let mut s = me.state.borrow_mut();
        let Some(meter) = meter else {
            if let Some(src) = s.glow_src.take() {
                src.remove();
                (s.glow.1, s.glow_drawn) = (0.0, 0.0);
                me.win.queue_draw();
            }
            return;
        };
        if s.glow_src.is_some() {
            return;
        }
        let weak = Rc::downgrade(me);
        // 50 ms: el medidor da veinte niveles por segundo
        s.glow_src = Some(glib::timeout_add_local(Duration::from_millis(50), move || {
            let Some(i) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let level = meter.live().level;
            let mut s = i.state.borrow_mut();
            let g = s.glow.1;
            s.glow.1 += (level - g) * if level > g { 0.85 } else { 0.32 };
            if (s.glow.1 - s.glow_drawn).abs() > 0.04 {
                s.glow_drawn = s.glow.1;
                i.win.queue_draw();
            }
            glib::ControlFlow::Continue
        }));
    }

    fn clear_hover_src(&self) {
        if let Some(src) = self.state.borrow_mut().hover_src.take() {
            src.remove();
        }
    }

    fn set_hover(&self, on: bool) {
        self.clear_hover_src();
        {
            let mut s = self.state.borrow_mut();
            s.card_hold = on && s.view_name == "card";
            s.hover = on;
            s.peek = false;
        }
        if !on {
            self.panel.go(collapse_page(self.recording.get()));
        }
        self.send(Ui::Refresh);
    }

    fn enter(me: &Rc<Self>) {
        me.state.borrow_mut().inside = true;
        // recién soltada tras arrastrar: no abrir
        if me.moving() || ahora() - me.state.borrow().last_drag_end < 0.4 {
            return;
        }
        me.later(style::HOVER_DELAY, |i| {
            if i.state.borrow().hover || i.state.borrow().peek {
                return;
            }
            let Some(n) = i.bubble_at() else {
                return i.set_hover(true);
            };
            // sobre una burbuja solo hay tooltip; la de la música crece con título y controles
            let musica = i.state.borrow().bubbles.get(n).is_some_and(|a| a.key == "media");
            if musica {
                i.state.borrow_mut().peek = true;
                i.send(Ui::Refresh);
            }
        });
    }

    fn leave(me: &Rc<Self>) {
        me.state.borrow_mut().inside = false;
        if me.moving() {
            return;
        }
        let edad = ahora() - me.state.borrow().nav_t;
        let ms = leave_delay(edad, me.panel.waiting(), me.typing(), &me.panel.page());
        me.later(ms.into(), |i| {
            if !i.typing() && !i.state.borrow().inside {
                i.set_hover(false);
            }
        });
    }

    /// Programa la apertura o el cierre; solo hay uno pendiente a la vez.
    fn later(self: &Rc<Self>, ms: u64, f: impl Fn(&Rc<Inner>) + 'static) {
        self.clear_hover_src();
        let weak = Rc::downgrade(self);
        let src = glib::timeout_add_local_once(Duration::from_millis(ms), move || {
            if let Some(i) = weak.upgrade() {
                i.state.borrow_mut().hover_src = None;
                f(&i);
            }
        });
        self.state.borrow_mut().hover_src = Some(src);
    }

    /// Clic sin arrastrar: burbuja → su página; píldora o pestaña → Inicio; tarjeta → su acción.
    /// En las demás vistas el clic es de sus propios botones.
    fn tap(&self) {
        let vista = self.state.borrow().view_name.clone();
        if vista == "card" {
            let cerrar = self
                .pointer()
                .is_some_and(|(x, y, _)| self.view.over_close(&self.win, x, y));
            if !cerrar {
                self.state.borrow_mut().card_hold = false;
                self.send(Ui::CardClick);
            }
            return;
        }
        let burbuja = self.bubble_at();
        // la burbuja de un agente que espera lleva a su ventana, no al panel
        let espera = burbuja.and_then(|n| self.state.borrow().bubbles.get(n).and_then(|a| a.key.strip_prefix("wait-").map(String::from)));
        if let Some(agent) = espera {
            self.send(Ui::Cmd(Cmd::AgentFocus(agent)));
            return;
        }
        let page = burbuja.and_then(|n| {
            let s = self.state.borrow();
            s.bubbles.get(n).map(|a| a.page.clone())
        });
        let edad = ahora() - self.state.borrow().last_drag_end;
        if let Some(page) = tap_page(&vista, page.as_deref(), edad) {
            self.open(&page);
        }
    }

    fn open(&self, page: &str) {
        self.panel.go(page);
        self.state.borrow_mut().nav_t = ahora();
        self.set_hover(true);
    }

    /// Pide el teclado en el siguiente giro: el foco puede cambiar con el estado prestado.
    fn ask_keyboard(me: &Rc<Self>) {
        let weak = Rc::downgrade(me);
        glib::idle_add_local_once(move || {
            if let Some(i) = weak.upgrade() {
                i.state.borrow().placement.focus(&i.win);
            }
        });
    }

    fn press(me: &Rc<Self>) {
        let Some((x, y, _)) = me.pointer() else { return };
        let mut s = me.state.borrow_mut();
        s.drag = Some(Drag {
            start: (x, y),
            moving: false,
            off: (0.0, 0.0),
            c: (0.0, 0.0),
        });
        if std::mem::replace(&mut s.polling, true) {
            return;
        }
        drop(s);
        // Los hijos con ventana propia se tragan el movimiento: se consulta el ratón en cada cuadro.
        let weak = Rc::downgrade(me);
        glib::timeout_add_local(Duration::from_millis(12), move || {
            let Some(i) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let sigue = i.state.borrow().drag.is_some();
            match i.pointer() {
                Some((x, y, true)) if sigue => {
                    Inner::drag_move(&i, x, y);
                    glib::ControlFlow::Continue
                }
                _ => {
                    i.state.borrow_mut().polling = false;
                    Inner::finish_drag(&i);
                    glib::ControlFlow::Break
                }
            }
        });
    }

    fn drag_move(me: &Rc<Self>, x: f64, y: f64) {
        let Some(mut d) = me.state.borrow().drag else {
            return;
        };
        let mut empieza = false;
        if !d.moving {
            if !is_drag(x - d.start.0, y - d.start.1) {
                return;
            }
            if me.typing() {
                me.state.borrow_mut().drag = None;
                return;
            }
            me.gesture.set_state(gtk::EventSequenceState::Claimed); // que ningún botón reciba el clic
            let s = me.state.borrow();
            let [w, h] = s.spring.cur;
            // en la píldora se agarra por donde se pulsó; abierta, se cierra bajo el ratón
            if s.view_name == "compact" {
                d.off = (
                    d.start.0 - s.pad.0 as f64 - w / 2.0,
                    d.start.1 - s.pad.1 as f64 - h / 2.0,
                );
            }
            d.moving = true;
            empieza = true;
        }
        {
            let mut s = me.state.borrow_mut();
            d.c = (s.applied.0 as f64 + x - d.off.0, s.applied.1 as f64 + y - d.off.1);
            s.drag = Some(d);
        }
        let (mw, mh) = me.mon_size();
        let vertical = matches!(nearest_edge(d.c.0, d.c.1, mw, mh), "left" | "right");
        let gira = vertical != me.vertical.get();
        if gira {
            me.set_vertical(vertical);
        }
        if empieza {
            me.set_cursor(Some("grabbing"));
            me.set_hover(false);
        } else if gira {
            me.send(Ui::Refresh);
        }
        me.place();
        me.win.queue_draw();
    }

    fn set_cursor(&self, name: Option<&str>) {
        if let Some(gw) = self.win.window() {
            let cursor = name.and_then(|n| gdk::Cursor::from_name(&self.win.display(), n));
            gw.set_cursor(cursor.as_ref());
        }
    }

    fn drag_end(me: &Rc<Self>, dx: f64, dy: f64) {
        if !Inner::finish_drag(me) && is_tap(dx, dy, ahora(), me.state.borrow().last_drag_end) {
            me.tap();
        }
    }

    /// Suelta la isla en el borde más cercano. `false` si no se estaba arrastrando.
    fn finish_drag(me: &Rc<Self>) -> bool {
        let (mw, mh) = me.mon_size();
        let Some(d) = me.state.borrow_mut().drag.take().filter(|d| d.moving) else {
            return false;
        };
        me.set_cursor(None);
        let (edge, pos) = drop_position(d.c.0, d.c.1, mw, mh);
        let pos = pos.clamp(0.0, 1.0);
        {
            let mut s = me.state.borrow_mut();
            let [w, h] = s.spring.cur;
            let (x0, y0) = (
                (s.last_xy.0 + s.pad.0) as f64,
                (s.last_xy.1 + s.pad.1) as f64,
            );
            // que viaje con suavidad desde donde se soltó hasta el borde
            let (tx, ty) = dock_xy(Some(edge), Some(pos), w, h, mw, mh, 0.0, None);
            s.spring.poff = [x0 - tx, y0 - ty];
            s.spring.pvel = [0.0, 0.0];
            s.placement.reset();
            s.last_drag_end = ahora();
        }
        *me.dock.borrow_mut() = Dock {
            edge: edge.into(),
            pos,
        };
        me.send(Ui::Docked);
        Inner::kick(me);
        true
    }
}

/// Conjunto de ventanas, una por monitor, con el tick y las señales de sesión cableados.
pub struct Islands {
    app: Application,
    core: Rc<RefCell<CoreState>>,
    dock: Rc<RefCell<Dock>>,
    config: Config,
    config_path: PathBuf,
    backend: &'static str,
    runtime: Rc<RefCell<Runtime>>,
    me: Weak<RefCell<Self>>,
    windows: HashMap<u32, IslandWindow>,
    lock: LockGuard,
    /// wf-recorder en marcha (Spectacle se controla solo).
    recorder: Option<std::process::Child>,
    _signals: Vec<gio::SignalSubscriptionId>,
    settings: Option<gio::Settings>,
}

impl Islands {
    pub fn new(
        app: &Application,
        core: Rc<RefCell<CoreState>>,
        config: Config,
        config_path: PathBuf,
        backend: &'static str,
        runtime: Rc<RefCell<Runtime>>,
    ) -> Rc<RefCell<Self>> {
        // El reloj empieza aquí para que el primer gesto no caiga en la gracia de 0,4 s.
        ahora();
        let me = Rc::new(RefCell::new(Self {
            app: app.clone(),
            core,
            dock: Rc::new(RefCell::new(config.dock.clone())),
            config,
            config_path,
            backend,
            runtime,
            me: Weak::new(),
            windows: HashMap::new(),
            lock: LockGuard::new(),
            recorder: None,
            _signals: Vec::new(),
            settings: None,
        }));
        me.borrow_mut().me = Rc::downgrade(&me);
        Self::install_skin(&me);
        me.borrow_mut().sync();
        if let Some(display) = gdk::Display::default() {
            let weak = Rc::downgrade(&me);
            display.connect_monitor_added(move |_, _| {
                if let Some(me) = weak.upgrade() {
                    me.borrow_mut().sync();
                }
            });
            let weak = Rc::downgrade(&me);
            display.connect_monitor_removed(move |_, _| {
                if let Some(me) = weak.upgrade() {
                    me.borrow_mut().sync();
                }
            });
        }
        Self::install_timers(&me);
        Self::install_session(&me);
        me
    }

    fn sync(&mut self) {
        let Some(display) = gdk::Display::default() else {
            return;
        };
        let disponibles: Vec<u32> = (0..display.n_monitors().max(0)).map(|i| i as u32).collect();
        let actuales: Vec<u32> = self.windows.keys().copied().collect();
        for cambio in sync_monitors(&actuales, &disponibles, self.lock.is_locked()) {
            match cambio {
                MonitorChange::Add(id, hidden) => {
                    if let Some(monitor) = display.monitor(id as i32) {
                        let win = IslandWindow::new(
                            &self.app,
                            &monitor,
                            self.backend,
                            self.dock.clone(),
                            hidden,
                        );
                        let (me, inner) = (self.me.clone(), Rc::downgrade(&win.inner));
                        win.on_ui(move |ui| {
                            // en el siguiente giro: la petición puede llegar durante un refresco
                            let (me, inner) = (me.clone(), inner.clone());
                            glib::idle_add_local_once(move || {
                                if let (Some(me), Some(inner)) = (me.upgrade(), inner.upgrade()) {
                                    me.borrow_mut().handle(ui, &IslandWindow { inner });
                                }
                            });
                        });
                        let meter = self.core.borrow().meter.clone();
                        win.inner.panel.home.spectrum.set_source(move || {
                            meter.want_detail();
                            let levels = meter.live().levels.clone();
                            levels
                        });
                        win.update(&mut self.core.borrow_mut());
                        self.windows.insert(id, win);
                    }
                }
                MonitorChange::Remove(id) => {
                    if let Some(win) = self.windows.remove(&id) {
                        unsafe { win.inner.win.destroy() };
                    }
                }
            }
        }
    }

    /// Atiende lo que pide una ventana (`Ui`).
    fn handle(&mut self, ui: Ui, win: &IslandWindow) {
        match ui {
            Ui::Refresh => {
                win.update(&mut self.core.borrow_mut());
                self.refresh_quick();
            }
            Ui::Cmd(c @ Cmd::PomoConf(..)) => {
                if let Cmd::PomoConf(work, short, long, every, auto) = c {
                    let p = &mut self.config.pomodoro;
                    (p.work, p.short, p.long, p.every, p.auto) = (work.clamp(1, 180), short.clamp(1, 60), long.clamp(1, 120), every.clamp(1, 12), auto);
                    self.save_config();
                }
                self.runtime.borrow_mut().command(c);
            }
            Ui::Cmd(c @ (Cmd::Style(_) | Cmd::Size(_) | Cmd::Bar(_) | Cmd::BarWidth(_) | Cmd::Primary(_) | Cmd::Secondary(_) | Cmd::FontFamily(_) | Cmd::FontScale(_) | Cmd::FontWeight(_) | Cmd::TabBubbles(_))) => {
                let (key, value) = match c {
                    Cmd::Style(k) => ("style", k.into()),
                    Cmd::Size(k) => ("size", k.into()),
                    Cmd::Bar(k) => ("bar", k.into()),
                    Cmd::TabBubbles(k) => ("tab_bubbles", k.into()),
                    Cmd::Primary(c) => ("primary", c.into()),
                    Cmd::Secondary(c) => ("secondary", c.into()),
                    Cmd::FontFamily(f) => ("font", f.into()),
                    Cmd::FontScale(p) => ("font_scale", p.into()),
                    Cmd::FontWeight(w) => ("font_weight", w.into()),
                    Cmd::BarWidth(px) => ("bar_width", px.into()),
                    _ => return,
                };
                self.config.extra.insert(key.into(), value);
                self.save_config();
                self.apply_skin();
            }
            Ui::Cmd(Cmd::Feature(name, on)) => {
                self.config.set_feature(name, on);
                self.save_config();
                CoreState::feature(&mut self.core.borrow_mut(), name, on);
                self.runtime.borrow_mut().feature_changed(name, on);
                self.update_all();
            }
            Ui::Cmd(Cmd::Quick("dnd")) if notifyd::serving() => {
                let on = !notifyd::dnd();
                notifyd::set_dnd(on);
                self.config.extra.insert("dnd".into(), on.into());
                self.save_config();
                self.runtime.borrow_mut().command(Cmd::Quick("dnd"));
            }
            Ui::Cmd(Cmd::Timer(min)) => {
                let mut core = self.core.borrow_mut();
                match min {
                    0 => core.stop_timer(),
                    m => core.start_timer(m as f64 * 60.0, Instant::now()),
                }
            }
            Ui::Cmd(Cmd::City(name)) => {
                self.config.city = Some(name.trim().to_string());
                self.save_config();
                self.runtime.borrow_mut().command(Cmd::City(name));
            }
            Ui::Cmd(Cmd::Shot(screen)) => self.shot(screen.then(|| win.geom())),
            Ui::Cmd(Cmd::Record(screen)) => self.record(screen.then(|| win.geom())),
            Ui::Cmd(cmd) => self.runtime.borrow_mut().command(cmd),
            Ui::CloseCard => {
                self.core.borrow_mut().close_event();
                self.update_all();
            }
            Ui::DismissAlert => {
                self.core.borrow_mut().dismiss_alert();
                self.update_all();
            }
            Ui::CardClick => {
                let aviso = self.core.borrow_mut().close_event();
                self.run(aviso.map(|n| n.action).unwrap_or_default(), win);
                self.update_all();
            }
            Ui::Docked => {
                self.config.dock = self.dock.borrow().clone();
                self.save_config();
                self.update_all();
            }
        }
    }

    fn save_config(&self) {
        // servidores recordados y carpetas de git los guarda el runtime: se toman del disco
        let disk = Config::load(&self.config_path);
        let mut c = self.config.clone();
        c.servers_recent = disk.servers_recent;
        c.git_folders = disk.git_folders;
        c.clone_dir = disk.clone_dir;
        c.git_ignored = disk.git_ignored;
        c.watch_hosts = disk.watch_hosts;
        c.presence = disk.presence;
        if let Err(e) = c.save(&self.config_path) {
            eprintln!("No se pudo guardar la configuración de la isla: {e}");
        }
    }

    /// Aplica tema, talla y barra guardados; los temas flotantes y «Papel» siguen el modo claro u oscuro del escritorio.
    fn apply_skin(&self) {
        let dark = self.settings.as_ref().is_some_and(|s| s.string("color-scheme") == "prefer-dark");
        let skin = skins::with_colors(skin_for(self.config.style(), dark), self.config.colors());
        // la talla crece con la letra
        let (family, percent, weight) = self.config.font();
        font::set(family, percent, weight);
        style::set_size(self.config.size(), skin.floating);
        crate::ui::bars::set(self.config.bar(), self.config.bar_width());
        skins::apply(skin);
        for win in self.windows.values() {
            win.inner.view.apply_size();
        }
        crate::ui::tabbub::set(self.config.extra.get("tab_bubbles").and_then(|v| v.as_str()).unwrap_or(crate::ui::tabbub::DEFAULT));
        self.update_all();
        for win in self.windows.values() {
            win.inner.win.queue_draw();
        }
        // los widgets releen la hoja en el cuadro siguiente: entonces se mide otra vez
        let core = self.core.clone();
        glib::timeout_add_local_once(Duration::from_millis(60), move || core.borrow_mut().changed("style"));
    }

    /// Acción de una tarjeta.
    fn run(&self, action: Action, win: &IslandWindow) {
        let mut core = self.core.borrow_mut();
        match action {
            Action::OpenUri(u) => core.open_uri(&u),
            Action::OpenWeb(u) => core.open_web(&u),
            Action::OpenGithub(u) => core.open_github(u.as_deref()),
            Action::OpenDrive(id) => {
                drop(core);
                self.runtime.borrow_mut().command(Cmd::OpenDrive(id));
            }
            a @ Action::SnoozeReminder { .. } => a.apply(&mut *core),
            Action::None => {}
            Action::JoinMeeting(u) => {
                drop(core);
                self.runtime.borrow_mut().command(Cmd::MeetJoin(u));
            }
            Action::LogMeeting(id) => {
                drop(core);
                self.runtime.borrow_mut().command(Cmd::MeetDone(id));
            }
            Action::OpenDay => {
                drop(core);
                win.inner.open("day");
            }
            _ => {
                drop(core);
                win.inner.open("home");
            }
        }
    }

    /// Con algún panel abierto, las casillas siguen los cambios hechos fuera de la isla.
    fn refresh_quick(&self) {
        if self.windows.values().any(|w| w.inner.state.borrow().hover) {
            self.runtime.borrow_mut().refresh_quick();
        }
    }

    fn update_all(&self) {
        let mut core = self.core.borrow_mut();
        for win in self.windows.values() {
            win.update(&mut core);
        }
    }

    /// Un tic por segundo: solo refresca si hay cambios, cambió el minuto o algo lleva cuenta.
    pub fn tick(&mut self) {
        self.refresh_quick();
        let ahora = Instant::now();
        let t = self.core.borrow_mut().tick(ahora, SystemTime::now());
        let cuenta = self.core.borrow().timer_remaining(ahora).is_some();
        if t.publish || t.minute_changed || cuenta {
            self.update_all();
        }
    }

    fn install_skin(me: &Rc<RefCell<Self>>) {
        // shortcut: solo lee la clave de GNOME/Budgie, KDE y Cinnamon entran con «Modos».
        let ajustes = gio::SettingsSchemaSource::default()
            .and_then(|s| s.lookup("org.gnome.desktop.interface", true))
            .filter(|s| s.has_key("color-scheme"))
            .map(|_| gio::Settings::new("org.gnome.desktop.interface"));
        if let Some(a) = &ajustes {
            let weak = Rc::downgrade(me);
            a.connect_changed(Some("color-scheme"), move |_, _| {
                if let Some(me) = weak.upgrade() {
                    me.borrow().apply_skin();
                }
            });
        }
        me.borrow_mut().settings = ajustes;
        me.borrow().apply_skin();
    }

    fn set_shown(&self, on: bool) {
        for win in self.windows.values() {
            if on {
                win.show();
            } else {
                win.hide();
            }
        }
    }

    /// Captura: la isla se esconde mientras eliges el área y vuelve al terminar.
    fn shot(&mut self, monitor: Option<String>) {
        self.set_shown(false);
        let weak = self.me.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
            glib::MainContext::default().spawn_local(async move {
                let r = gio::spawn_blocking(move || crate::services::shots::take(monitor))
                    .await
                    .unwrap_or_else(|_| Err("No se pudo capturar".into()));
                let Some(me) = weak.upgrade() else { return };
                let mut me = me.borrow_mut();
                me.sync();
                me.set_shown(true);
                let mut core = me.core.borrow_mut();
                match r {
                    Ok(path) => {
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let mut card = Notice::card("camera-photo-symbolic", "Captura", "Guardada y copiada al portapapeles", &name);
                        card.cat = Some("user");
                        card.action = Action::OpenUri(gio::File::for_path(&path).uri().to_string());
                        core.show_event(7.0, card);
                    }
                    Err(e) if e.is_empty() => {}
                    Err(e) => core.show_event(4.0, Notice::pill("dialog-warning-symbolic", &e, Some("red"))),
                }
            });
        });
    }

    /// Graba (o detiene la grabación con wf-recorder).
    fn record(&mut self, monitor: Option<String>) {
        if let Some(child) = self.recorder.take() {
            let since = self.core.borrow().services.record_since;
            let weak = self.me.clone();
            glib::MainContext::default().spawn_local(async move {
                let ok = gio::spawn_blocking(move || crate::services::shots::stop_record(child)).await.unwrap_or(false);
                let Some(me) = weak.upgrade() else { return };
                let me = me.borrow();
                let mut core = me.core.borrow_mut();
                core.services.record_since = None;
                core.set_recorder_active(false);
                let secs = since.map_or(0.0, |s| crate::services::runtime::epoch() - s);
                let n = if ok {
                    let mut c = Notice::card("media-record-symbolic", "Grabación guardada", "En Vídeos → Grabaciones", &fmt_secs(secs));
                    c.action = Action::OpenUri(gio::File::for_path(glib::user_special_dir(glib::UserDirectory::Videos).unwrap_or_default().join("Grabaciones")).uri().to_string());
                    c
                } else {
                    Notice::pill("dialog-error-symbolic", "La grabación falló", Some("red"))
                };
                core.show_event(8.0, n);
            });
            return;
        }
        let weak = self.me.clone();
        let grim = crate::services::shots::tool() == Some(crate::services::shots::Tool::Grim);
        if grim && monitor.is_none() {
            self.set_shown(false); // que la isla no tape el área al elegirla
        }
        glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
            glib::MainContext::default().spawn_local(async move {
                let r = gio::spawn_blocking(move || crate::services::shots::start_record(monitor))
                    .await
                    .unwrap_or_else(|_| Err("No se pudo empezar a grabar".into()));
                let Some(me) = weak.upgrade() else { return };
                let mut me = me.borrow_mut();
                me.sync();
                me.set_shown(true);
                match r {
                    Ok(crate::services::shots::Recording::Wf(child, _)) => {
                        me.recorder = Some(child);
                        let mut core = me.core.borrow_mut();
                        core.services.record_since = Some(crate::services::runtime::epoch());
                        core.set_recorder_active(true);
                    }
                    Ok(crate::services::shots::Recording::Spectacle) => {}
                    Err(e) if e.is_empty() => {}
                    Err(e) => me.core.borrow_mut().show_event(4.0, Notice::pill("dialog-error-symbolic", &e, Some("red"))),
                }
            });
        });
    }

    pub fn set_locked(&mut self, locked: bool) {
        let efectos = self.lock.set_locked(locked);
        self.runtime.borrow_mut().set_locked(locked);
        for efecto in efectos {
            match efecto {
                LockEffect::Hide => {
                    for win in self.windows.values() {
                        win.hide();
                    }
                }
                LockEffect::Show => {
                    self.sync();
                    for win in self.windows.values() {
                        win.show();
                    }
                }
                LockEffect::ClearClipboard => self.runtime.borrow_mut().clear_clipboard(),
                LockEffect::Welcome => {} // T9 conectará el saludo de identidad
            }
        }
    }

    fn install_timers(me: &Rc<RefCell<Self>>) {
        let weak = Rc::downgrade(me);
        glib::timeout_add_local(Duration::from_millis(1000), move || {
            if let Some(me) = weak.upgrade() {
                me.borrow_mut().tick();
            }
            glib::ControlFlow::Continue
        });
        // Un aviso nuevo se ve al momento, sin esperar al siguiente tic.
        let weak = Rc::downgrade(me);
        me.borrow().core.borrow_mut().on_wake(Rc::new(move || {
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(me) = weak.upgrade() {
                    me.borrow_mut().tick();
                }
            });
        }));
    }

    fn install_session(me: &Rc<RefCell<Self>>) {
        let Some(bus) = session::real_bus() else {
            return;
        };
        let Some(path) = session::session_path(&bus) else {
            return;
        };
        let mut señales = Vec::new();
        let weak = Rc::downgrade(me);
        señales.extend(session::subscribe_session(&bus, &path, move |valor| {
            let Some(me) = weak.upgrade() else { return };
            match valor {
                "lock" => me.borrow_mut().set_locked(true),
                "unlock" => me.borrow_mut().set_locked(false),
                _ if valor.starts_with("locked-hint:") => {
                    me.borrow_mut().set_locked(valor.ends_with("sí"));
                }
                _ => {}
            }
        }));
        let weak = Rc::downgrade(me);
        señales.push(session::subscribe_sleep(&bus, move |awake| {
            if awake {
                let Some(me) = weak.upgrade() else { return };
                me.borrow_mut().tick();
            }
        }));
        me.borrow_mut()._signals = señales;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ahora_avanza() {
        let a = ahora();
        std::thread::sleep(Duration::from_millis(50));
        assert!(ahora() - a >= 0.05, "ahora() no avanza");
    }

    // Única prueba GTK del binario: GTK exige el hilo que llamó a `gtk::init`.
    #[test]
    fn contenido_visible_al_crear() {
        if gtk::init().is_err() {
            eprintln!("sin sesión gráfica: se omite contenido_visible_al_crear");
            return;
        }
        let app = Application::new(None, Default::default());
        app.register(None::<&gio::Cancellable>)
            .expect("registrar app");
        let monitor = gdk::Display::default()
            .and_then(|d| d.monitor(0))
            .expect("monitor 0");
        let win = IslandWindow::new(
            &app,
            &monitor,
            "toplevel",
            Rc::new(RefCell::new(Dock::default())),
            false,
        );
        assert!(win.inner.view.root.is_visible(), "la píldora no se muestra");

        // Panel: existe en el Stack y un clic en la píldora compacta lo abre en Inicio.
        assert!(
            win.inner.view.stack.child_by_name("panel").is_some(),
            "falta la vista panel"
        );
        let mut core = CoreState::new();
        win.update(&mut core);
        assert_eq!(win.inner.state.borrow().view_name, "compact");
        win.inner.state.borrow_mut().last_drag_end = -10.0;
        win.inner.tap();
        assert!(win.inner.state.borrow().hover, "el clic no expande");
        win.update(&mut core);
        assert_eq!(win.inner.state.borrow().view_name, "panel");
        assert_eq!(win.inner.panel.page(), "home");
        // Plegar vuelve a la píldora compacta.
        win.inner.set_hover(false);
        win.update(&mut core);
        assert_eq!(win.inner.state.borrow().view_name, "compact");
        unsafe { win.inner.win.destroy() };
    }
}
