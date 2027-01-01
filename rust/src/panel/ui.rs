//! Capa GTK del panel: un `Stack` de páginas que se pintan desde los estados puros de `pages`.

use crate::fmt::{bat_icon, fmt_secs};
use crate::pages::data::LiveCtx;
use crate::pages::states::HomeState;
use crate::pages::Page;
use crate::panel::pages::{self, act_button, View};
use crate::panel::Cmd;
use crate::services::quick::Quick;
use crate::services::audio_out::Output;
use crate::services::backlight;
use crate::ui::bars::Bar;
use crate::ui::draw::{Spectrum, WeatherIcon};
use crate::ui::pill_view::{media_buttons, set_play_icon, MediaCallback};
use crate::ui::skins::Rgb;
use crate::ui::widgets::{button, icon_image, label, set_accent, set_class, Art, Tile};
use gtk::gdk_pixbuf::Pixbuf;
use gtk::pango::EllipsizeMode;
use gtk::prelude::*;
use gtk::{Align, Grid, Image, Label, Orientation, Scale, Stack};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub type OnCmd = Rc<RefCell<Box<dyn Fn(Cmd)>>>;

/// Reproductor de Inicio: carátula, controles, avance y barras de sonido.
struct Player {
    area: gtk::Box,
    art: Art,
    title: Label,
    artist: Label,
    play: Image,
    pos: Label,
    len: Label,
    bar: Bar,
    /// Posición y duración, para saltar con el teclado.
    at: Rc<Cell<(f64, f64)>>,
    players: gtk::FlowBox,
    /// Botones puestos ahora: bus y nombre de cada uno.
    listed: RefCell<Vec<(String, String)>>,
}

/// Salidas de audio: el botón junto al volumen y la lista que despliega.
struct Sinks {
    toggle: gtk::Button,
    list: gtk::Box,
    shown: RefCell<Vec<Output>>,
}

/// Segundos que mueve cada flecha del teclado.
const SEEK_STEP: f64 = 5.0;

/// Casillas en el orden en que se ven: clave, icono y nombre.
const TILES: [(&str, &str, &str); 9] = [
    ("wifi", "network-wireless-symbolic", "Wi-Fi"),
    ("bt", "bluetooth-active-symbolic", "Bluetooth"),
    ("airplane", "airplane-mode-symbolic", "Avión"),
    ("dnd", "notifications-disabled-symbolic", "No molestar"),
    ("dark", "dark-mode-symbolic", "Oscuro"),
    ("night", "night-light-symbolic", "Luz nocturna"),
    ("saver", "power-profile-power-saver-symbolic", "Ahorro"),
    ("awake", "caffeine-cup-full-symbolic", "Despierto"),
    ("charge", "battery-level-80-symbolic", "Cuidar batería"),
];

/// Inicio: reloj, fecha, batería, clima, música, volumen y ajustes rápidos.
// shortcut: faltan los accesos a las páginas que aún no están en Rust, cada uno llega con la suya
pub struct HomeView {
    pub root: gtk::Box,
    pub clock: Label,
    pub date: Label,
    pub battery: Label,
    bat_icon: Image,
    privacy: Label,
    weather: gtk::Button,
    dev: gtk::Box,
    /// Proyecto en el que trabajas: botón con nombre, rama, cambios y PR.
    context: (gtk::Button, Label, Label),
    dev_buttons: Vec<(&'static str, gtk::Button)>,
    badge: Label,
    weather_icon: WeatherIcon,
    weather_text: Label,
    player: Player,
    pub spectrum: Spectrum,
    vol_icon: Image,
    pub scale: Scale,
    vol_text: Label,
    /// La barra se mueve por programa: no reenviar el valor.
    vol_lock: Rc<Cell<bool>>,
    sinks: Sinks,
    cmd: OnCmd,
    /// Fila, barra y texto del brillo; oculta si la pantalla no lo tiene.
    bright: (gtk::Box, Scale, Label),
    grid: Grid,
    tiles: Vec<Tile>,
    /// Casillas colocadas ahora en la rejilla.
    shown: RefCell<Vec<bool>>,
    state: RefCell<HomeState>,
}

pub fn plain(text: &str, cls: &str) -> Label {
    let lb = label(text, Some(cls));
    lb.set_ellipsize(EllipsizeMode::None);
    lb
}

impl HomeView {
    fn new(cmd: &OnCmd) -> Self {
        let root = gtk::Box::new(Orientation::Vertical, 12);
        root.set_margin_start(14);
        root.set_margin_end(14);
        root.set_margin_top(12);
        root.set_margin_bottom(14);
        let top = gtk::Box::new(Orientation::Horizontal, 12);
        let clock = plain("", "bigclock");
        top.pack_start(&clock, false, false, 0);
        let side = gtk::Box::new(Orientation::Vertical, 2);
        side.set_valign(Align::Center);
        let date = label("", Some("artist"));
        date.set_xalign(1.0);
        let bat = gtk::Box::new(Orientation::Horizontal, 5);
        bat.set_halign(Align::End);
        let bat_icon = Image::new();
        let battery = plain("", "dim");
        bat.pack_start(&bat_icon, false, false, 0);
        bat.pack_start(&battery, false, false, 0);
        let privacy = plain("", "small");
        privacy.set_xalign(1.0);
        privacy.set_no_show_all(true);
        let wbox = gtk::Box::new(Orientation::Horizontal, 5);
        let weather_icon = WeatherIcon::new(18, false);
        let weather_text = plain("", "dim");
        wbox.pack_start(&weather_icon.area, false, false, 0);
        wbox.pack_start(&weather_text, false, false, 0);
        let weather = button("wlink", None, Some("Ver el clima"));
        weather.set_halign(Align::End);
        weather.add(&wbox);
        let cb = cmd.clone();
        weather.connect_clicked(move |_| (cb.borrow())(Cmd::Go("weather")));
        side.pack_start(&date, false, false, 0);
        side.pack_start(&bat, false, false, 0);
        side.pack_start(&privacy, false, false, 0);
        side.pack_start(&weather, false, false, 0);
        top.pack_end(&side, true, true, 0);
        root.pack_start(&top, false, false, 0);

        let spectrum = Spectrum::new(38);
        let player = Self::build_player(cmd, &spectrum);
        root.pack_start(&player.area, false, false, 0);

        let vol = gtk::Box::new(Orientation::Horizontal, 8);
        let vol_icon = icon_image("audio-volume-high-symbolic", 0);
        let mute = button("ctrl", None, Some("Silenciar"));
        mute.add(&vol_icon);
        let cb = cmd.clone();
        mute.connect_clicked(move |_| (cb.borrow())(Cmd::Mute));
        let scale = Scale::with_range(Orientation::Horizontal, 0.0, 100.0, 1.0);
        scale.set_draw_value(false);
        scale.set_hexpand(true);
        let vol_lock = Rc::new(Cell::new(false));
        let (cb, lock) = (cmd.clone(), vol_lock.clone());
        scale.connect_value_changed(move |s| {
            if !lock.get() {
                (cb.borrow())(Cmd::Volume(s.value() / 100.0));
            }
        });
        let vol_text = plain("", "time-small");
        vol_text.set_width_chars(4);
        vol.pack_start(&mute, false, false, 0);
        vol.pack_start(&scale, true, true, 0);
        vol.pack_start(&vol_text, false, false, 0);
        let sinks = Sinks {
            toggle: button("ctrl", None, Some("Elegir la salida de audio")),
            list: gtk::Box::new(Orientation::Vertical, 4),
            shown: RefCell::default(),
        };
        sinks.toggle.add(&icon_image("pan-down-symbolic", 0));
        sinks.toggle.show_all();
        for w in [sinks.toggle.upcast_ref::<gtk::Widget>(), sinks.list.upcast_ref()] {
            w.set_no_show_all(true);
            w.hide();
        }
        let (cb, list) = (cmd.clone(), sinks.list.clone());
        sinks.toggle.connect_clicked(move |_| {
            list.set_visible(!list.get_visible());
            (cb.borrow())(Cmd::Measure);
        });
        vol.pack_start(&sinks.toggle, false, false, 0);
        root.pack_start(&vol, false, false, 0);
        root.pack_start(&sinks.list, false, false, 0);

        let bright = gtk::Box::new(Orientation::Horizontal, 8);
        let bright_icon = icon_image("display-brightness-symbolic", 0);
        // misma columna que el botón de silenciar
        let col = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
        col.add_widget(&mute);
        col.add_widget(&bright_icon);
        let bright_scale = Scale::with_range(Orientation::Horizontal, (backlight::MIN * 100.0).round(), 100.0, 1.0);
        bright_scale.set_draw_value(false);
        bright_scale.set_tooltip_text(Some("Brillo de la pantalla"));
        let (cb, lock) = (cmd.clone(), vol_lock.clone());
        bright_scale.connect_value_changed(move |s| {
            if !lock.get() {
                (cb.borrow())(Cmd::Brightness(s.value() / 100.0));
            }
        });
        let bright_text = plain("", "time-small");
        bright_text.set_width_chars(4);
        bright.pack_start(&bright_icon, false, false, 0);
        bright.pack_start(&bright_scale, true, true, 0);
        bright.pack_start(&bright_text, false, false, 0);
        bright.show_all();
        bright.set_no_show_all(true);
        bright.hide();
        root.pack_start(&bright, false, false, 0);

        let grid = Grid::new();
        grid.set_column_homogeneous(true);
        grid.set_row_spacing(8);
        grid.set_column_spacing(4);
        let tiles = TILES
            .iter()
            .map(|(key, icon, title)| {
                let cb = cmd.clone();
                let toggle = move || (cb.borrow())(Cmd::Quick(key));
                let open = matches!(*key, "wifi" | "bt").then(|| {
                    let cb = cmd.clone();
                    move || (cb.borrow())(Cmd::Go(key))
                });
                let tile = Tile::new(icon, title, toggle, open);
                tile.area.show_all();
                tile
            })
            .collect();
        root.pack_start(&grid, false, false, 0);

        let badge = label("", Some("badge"));
        let rows: [&[(&str, &str, &str, Cmd)]; 2] = [
            &[
                ("applets-screenshooter-symbolic", "Recorte", "Capturar un área (arrastra un rectángulo)", Cmd::Shot(false)),
                ("view-fullscreen-symbolic", "Pantalla", "Capturar esta pantalla completa", Cmd::Shot(true)),
                ("media-record-symbolic", "Grabar", "Grabar un área de la pantalla", Cmd::Record(false)),
                ("edit-paste-symbolic", "Copias", "Historial del portapapeles", Cmd::Go("clip")),
                ("preferences-system-notifications-symbolic", "Avisos", "Notificaciones", Cmd::Go("notifs")),
            ],
            &[
                ("media-removable-symbolic", "USB", "Medios extraíbles", Cmd::Go("usb")),
                ("timer-symbolic", "Pomodoro", "Pomodoro", Cmd::Go("pomo")),
                ("alarm-symbolic", "Alarma", "Temporizador", Cmd::Go("timer")),
                ("system-shutdown-symbolic", "Energía", "Bloquear, suspender o apagar", Cmd::Go("power")),
                ("preferences-system-symbolic", "Ajustes", "Configuración del sistema", Cmd::Settings("")),
                ("view-more-symbolic", "Más", "Temas, herramientas y funciones", Cmd::Go("more")),
            ],
        ];
        for items in rows {
            let links = gtk::Box::new(Orientation::Horizontal, 6);
            for (icon, text, tip, c) in items {
                let b = act_button(icon, text, tip, cmd, c.clone());
                if matches!(c, Cmd::Go("notifs")) {
                    // contador de avisos sin leer encima del botón
                    let ov = gtk::Overlay::new();
                    ov.add(&b);
                    badge.set_halign(gtk::Align::End);
                    badge.set_valign(gtk::Align::Start);
                    badge.set_no_show_all(true);
                    ov.add_overlay(&badge);
                    links.pack_start(&ov, true, true, 0);
                    continue;
                }
                links.pack_start(&b, true, true, 0);
            }
            root.pack_start(&links, false, false, 0);
        }

        let dev = gtk::Box::new(Orientation::Vertical, 6);
        dev.pack_start(&label("DEV", Some("section")), false, false, 0);
        let line = gtk::Box::new(Orientation::Horizontal, 5);
        line.set_homogeneous(true);
        let mut dev_buttons = Vec::new();
        for (key, icon, text, tip, page) in [
            ("servers", "network-server-symbolic", "Servidores", "Servidores locales y Docker", "servers"),
            ("git", "folder-symbolic", "Proyectos", "Tus repos con su rama, cambios, PR, CI y despliegues", "projects"),
            ("day_tasks", "document-edit-symbolic", "Mi día", "Tu tarea actual, su tiempo y el resumen de hoy", "day"),
            ("agents", "utilities-terminal-symbolic", "Agentes", "Agentes en marcha, tokens y cuota", "agents"),
        ] {
            let b = act_button(icon, text, tip, cmd, Cmd::Go(page));
            line.pack_start(&b, true, true, 0);
            dev_buttons.push((key, b));
        }
        dev.pack_start(&line, false, false, 0);
        let ctx_btn = button("row", None, Some("Proyecto en el que trabajas: abre Proyectos"));
        let ctx_box = gtk::Box::new(Orientation::Horizontal, 8);
        ctx_box.pack_start(&icon_image("emblem-shared-symbolic", 16), false, false, 0);
        let ctx_name = label("", Some("subtitle"));
        let ctx_sub = label("", Some("dim small"));
        ctx_box.pack_start(&ctx_name, false, false, 0);
        ctx_box.pack_start(&ctx_sub, true, true, 0);
        ctx_btn.add(&ctx_box);
        {
            let cb = cmd.clone();
            ctx_btn.connect_clicked(move |_| (cb.borrow())(Cmd::Go("projects")));
        }
        dev.pack_start(&ctx_btn, false, false, 0);
        dev.show_all();
        ctx_btn.set_no_show_all(true);
        dev.set_no_show_all(true);
        for (_, b) in &dev_buttons {
            b.set_no_show_all(true);
        }
        root.pack_start(&dev, false, false, 0);
        Self {
            dev,
            context: (ctx_btn, ctx_name, ctx_sub),
            dev_buttons,
            badge,
            root,
            clock,
            date,
            battery,
            bat_icon,
            privacy,
            weather,
            weather_icon,
            weather_text,
            player,
            spectrum,
            vol_icon,
            scale,
            vol_text,
            vol_lock,
            sinks,
            cmd: cmd.clone(),
            bright: (bright, bright_scale, bright_text),
            grid,
            tiles,
            shown: RefCell::default(),
            state: RefCell::new(HomeState::default()),
        }
    }

    fn build_player(cmd: &OnCmd, spectrum: &Spectrum) -> Player {
        let area = gtk::Box::new(Orientation::Vertical, 6);
        let row = gtk::Box::new(Orientation::Horizontal, 10);
        let art = Art::new(44, 10);
        let txt = gtk::Box::new(Orientation::Vertical, 1);
        txt.set_valign(Align::Center);
        let (title, artist) = (label("", Some("subtitle")), label("", Some("artist")));
        txt.pack_start(&title, false, false, 0);
        txt.pack_start(&artist, false, false, 0);
        row.pack_start(&art.area, false, false, 0);
        row.pack_start(&txt, true, true, 0);
        let cb = cmd.clone();
        let media: MediaCallback =
            Rc::new(RefCell::new(Box::new(move |m| (cb.borrow())(Cmd::Media(m)))));
        let play = media_buttons(&row, &media);
        let prog = gtk::Box::new(Orientation::Horizontal, 8);
        let (pos, len) = (plain("0:00", "time-small"), plain("0:00", "time-small"));
        let bar = Bar::new(true);
        let at = Rc::new(Cell::new((0.0, 0.0)));
        let (cb, time, lb) = (cmd.clone(), at.clone(), pos.clone());
        bar.on_seek(move |f, done| {
            let to = f * time.get().1;
            lb.set_text(&fmt_secs(to));
            if done {
                (cb.borrow())(Cmd::Seek(to));
            }
        });
        let (cb, time) = (cmd.clone(), at.clone());
        bar.area().connect_key_press_event(move |_, e| {
            let by = match e.keyval() {
                gtk::gdk::keys::constants::Left => -SEEK_STEP,
                gtk::gdk::keys::constants::Right => SEEK_STEP,
                _ => return gtk::glib::Propagation::Proceed,
            };
            let (now, len) = time.get();
            let to = (now + by).clamp(0.0, len);
            time.set((to, len)); // varias pulsaciones seguidas se suman
            (cb.borrow())(Cmd::Seek(to));
            gtk::glib::Propagation::Stop
        });
        if let Some(a) = bar.area().accessible() {
            a.set_role(gtk::atk::Role::Slider);
            a.set_name("Posición en la canción");
        }
        let players = gtk::FlowBox::new();
        players.set_selection_mode(gtk::SelectionMode::None);
        players.set_max_children_per_line(4);
        players.set_column_spacing(6);
        players.set_row_spacing(6);
        players.set_no_show_all(true);
        prog.pack_start(&pos, false, false, 0);
        prog.pack_start(bar.area(), true, true, 0);
        prog.pack_start(&len, false, false, 0);
        let spec = button("spec", None, Some("Clic para pausar o reanudar"));
        spec.add(&spectrum.area);
        spec.connect_clicked(move |_| (media.borrow())("PlayPause"));
        area.pack_start(&players, false, false, 0);
        area.pack_start(&row, false, false, 0);
        area.pack_start(&prog, false, false, 0);
        area.pack_start(&spec, false, false, 0);
        area.show_all();
        area.set_no_show_all(true);
        area.hide();
        Player {
            area,
            art,
            title,
            artist,
            play,
            pos,
            len,
            bar,
            at,
            players,
            listed: RefCell::default(),
        }
    }

    fn render(&self, c: &LiveCtx) {
        self.badge.set_text(&c.unread.min(99).to_string());
        self.badge.set_visible(c.unread > 0);
        let mut s = self.state.borrow_mut();
        s.live(c);
        self.clock.set_text(&s.clock);
        self.date.set_text(&s.date);
        self.battery.set_text(&s.battery);
        let b = &c.battery;
        self.bat_icon.set_visible(b.present);
        if b.present {
            self.bat_icon
                .set_from_icon_name(Some(bat_icon(b.percent, b.charging)), gtk::IconSize::Menu);
            let accent = if b.charging {
                Some("green")
            } else if b.percent <= 15.0 {
                Some("red")
            } else {
                None
            };
            set_accent(&self.bat_icon, accent);
        }
        let p = &c.privacy;
        self.privacy.set_text(&s.privacy);
        self.privacy
            .set_visible(!p.cam.is_empty() || !p.mic.is_empty());
        let accent = if p.cam.is_empty() { "orange" } else { "green" };
        set_accent(&self.privacy, Some(accent));
        self.weather.set_visible(c.weather.data.is_some());
        let on = |key: &str| c.features.iter().any(|(k, on)| *k == key && *on);
        for (key, b) in &self.dev_buttons {
            b.set_visible(on(key) || (*key == "git" && on("github")));
        }
        // a la vista: commits por subir y por bajar de todos tus repos
        if let Some((_, b)) = self.dev_buttons.iter().find(|(k, _)| *k == "git") {
            let (up, down) = crate::dev::repo::pending(&c.dev.repos);
            let mut text = "Proyectos".to_string();
            if up > 0 {
                text.push_str(&format!(" ↑{up}"));
            }
            if down > 0 {
                text.push_str(&format!(" ↓{down}"));
            }
            let lb = b.child().and_then(|w| w.downcast::<gtk::Box>().ok()).and_then(|bx| bx.children().get(1).cloned()).and_then(|w| w.downcast::<Label>().ok());
            if let Some(lb) = lb {
                lb.set_text(&text);
            }
            b.set_tooltip_text(Some(&format!("Tus repos: {up} commits por subir y {down} por bajar")));
        }
        let ctx = c.dev.context.as_ref().filter(|_| on("context"));
        if let Some(x) = ctx {
            self.context.1.set_text(&x.name);
            self.context.2.set_text(&crate::dev::context::summary(x));
            self.context.0.set_tooltip_text(Some(&x.path));
        }
        self.context.0.set_visible(ctx.is_some());
        self.dev.set_visible(ctx.is_some() || on("github") || self.dev_buttons.iter().any(|(k, _)| on(k)));
        if let Some(w) = &c.weather.data {
            self.weather_text.set_text(&s.weather);
            self.weather_icon.set_kind(&w.kind);
        }

        self.player.area.set_visible(c.media.is_some());
        if let Some(m) = &c.media {
            let p = &self.player;
            p.title.set_text(&m.title);
            p.artist
                .set_text(if m.artist.is_empty() { &m.album } else { &m.artist });
            set_play_icon(&p.play, c.playing);
            let known = m.length > 0.0;
            p.bar.set_seekable(known && m.can_seek);
            p.at.set((m.position, m.length));
            let time = fmt_secs(m.position);
            if !p.bar.dragging() {
                p.pos.set_text(&time);
            }
            p.len.set_text(&if known {
                fmt_secs(m.length)
            } else {
                "--:--".into()
            });
            p.bar.set_value(Some(if known { m.position / m.length } else { 0.0 }));
            p.bar.set_moving(c.playing);
            if let Some(a) = p.bar.area().accessible() {
                a.set_description(&format!("{time} de {}", p.len.text()));
            }
            self.render_players(&c.players, &m.player);
        }
        self.render_sinks(&c.sinks);

        if !self.scale.has_grab() {
            self.vol_lock.set(true);
            self.scale.set_value((c.volume.value * 100.0).round());
            self.vol_lock.set(false);
        }
        self.vol_text.set_text(&s.volume);
        let icon = if c.volume.muted {
            "audio-volume-muted-symbolic"
        } else {
            "audio-volume-high-symbolic"
        };
        self.vol_icon
            .set_from_icon_name(Some(icon), gtk::IconSize::Menu);
    }

    fn render_players(&self, all: &[(String, String)], now: &str) {
        let p = &self.player;
        if *p.listed.borrow() != all {
            p.players.foreach(|w| p.players.remove(w));
            for (bus, name) in all {
                let b = button("chip", None, Some(&format!("Controlar {name}")));
                let lb = label(name, None);
                lb.set_xalign(0.5);
                lb.set_max_width_chars(14);
                b.add(&lb);
                let (cb, bus) = (self.cmd.clone(), bus.clone());
                b.connect_clicked(move |_| (cb.borrow())(Cmd::Player(bus.clone())));
                let cell = gtk::FlowBoxChild::new();
                cell.set_can_focus(false); // el foco es del botón
                cell.add(&b);
                cell.show_all();
                p.players.add(&cell);
            }
            *p.listed.borrow_mut() = all.to_vec();
        }
        p.players.set_visible(all.len() > 1);
        for (cell, (bus, _)) in p.players.children().iter().zip(all) {
            if let Some(b) = cell.downcast_ref::<gtk::FlowBoxChild>().and_then(|c| c.child()) {
                set_class(&b, "on", bus == now);
            }
        }
    }

    fn render_sinks(&self, all: &[Output]) {
        let s = &self.sinks;
        if *s.shown.borrow() == all {
            return;
        }
        s.list.foreach(|w| s.list.remove(w));
        for o in all {
            let b = button("row", None, None);
            let line = gtk::Box::new(Orientation::Horizontal, 8);
            line.pack_start(&icon_image(o.icon, 16), false, false, 0);
            line.pack_start(&label(&o.name, None), true, true, 0);
            if o.active {
                line.pack_end(&icon_image("object-select-symbolic", 16), false, false, 0);
                b.set_tooltip_text(Some("Salida en uso"));
            }
            b.add(&line);
            b.show_all();
            let (cb, o) = (self.cmd.clone(), o.clone());
            b.connect_clicked(move |_| (cb.borrow())(Cmd::Output(o.clone())));
            s.list.add(&b);
        }
        s.toggle.set_visible(all.len() > 1);
        if all.len() < 2 {
            s.list.hide();
        }
        *s.shown.borrow_mut() = all.to_vec();
    }

    /// Carátula y su color en el reproductor.
    pub fn set_art(&self, art: Option<&Pixbuf>, color: Rgb) {
        self.player.art.set_pixbuf(art.cloned());
        self.spectrum.set_color(color);
    }

    /// Estado de las casillas; las que este equipo no tiene no se colocan.
    pub fn set_quick(&self, q: &Quick) {
        let (row, scale, text) = &self.bright;
        row.set_visible(q.brightness.is_some());
        if let Some(v) = q.brightness {
            if !scale.has_grab() {
                self.vol_lock.set(true);
                scale.set_value((v * 100.0).round());
                self.vol_lock.set(false);
            }
            text.set_text(&format!("{:.0}%", v * 100.0));
        }
        let s = self.state.borrow();
        let on = |v: Option<bool>, yes: &str| {
            let text = if v == Some(true) { yes } else { "" };
            (v, text.to_string(), None)
        };
        let icon = |v: Option<bool>, yes, no| Some(if v == Some(true) { yes } else { no });
        // (encendida, texto, icono), en el orden de `TILES`
        let states: [(Option<bool>, String, Option<&str>); 9] = [
            (
                q.wifi,
                s.wifi_tile.clone(),
                icon(
                    q.wifi,
                    "network-wireless-symbolic",
                    "network-wireless-disabled-symbolic",
                ),
            ),
            (
                q.bt,
                s.bt_tile.clone(),
                icon(
                    q.bt,
                    "bluetooth-active-symbolic",
                    "bluetooth-disabled-symbolic",
                ),
            ),
            on(q.airplane, "Activado"),
            on(q.dnd, "Activado"),
            on(q.dark, "Activado"),
            on(q.night, "Activada"),
            (
                q.profile.as_ref().map(|p| p == "power-saver"),
                s.saver.clone(),
                None,
            ),
            on(q.awake, "Activado"),
            (q.charge.map(|c| c.0), s.charge.clone(), None),
        ];
        for (tile, (state, text, icon)) in self.tiles.iter().zip(&states) {
            tile.set(*state == Some(true), text, *icon);
        }
        let visible: Vec<bool> = states.iter().map(|s| s.0.is_some()).collect();
        if *self.shown.borrow() == visible {
            return;
        }
        for child in self.grid.children() {
            self.grid.remove(&child);
        }
        let tiles: Vec<&Tile> = self
            .tiles
            .iter()
            .zip(&visible)
            .filter_map(|(t, v)| v.then_some(t))
            .collect();
        let cols = if tiles.len() > 8 { 5 } else { 4 };
        for (i, t) in tiles.iter().enumerate() {
            let i = i as i32;
            self.grid.attach(&t.area, i % cols, i / cols, 1, 1);
        }
        *self.shown.borrow_mut() = visible;
    }
}

/// Panel expandido: páginas en un `Stack`; las que aún no tienen vista caen en Inicio.
pub struct Panel {
    pub root: Stack,
    pub home: HomeView,
    views: Vec<(&'static str, Box<dyn View>)>,
    on_cmd: OnCmd,
    page: RefCell<String>,
}

impl Panel {
    pub fn new() -> Self {
        let root = Stack::new();
        root.set_hhomogeneous(false);
        root.set_vhomogeneous(false);
        root.set_transition_type(gtk::StackTransitionType::Crossfade);
        root.set_transition_duration(150);
        let on_cmd: OnCmd = Rc::new(RefCell::new(Box::new(|_| {})));
        let home = HomeView::new(&on_cmd);
        // el stack muestra la primera página visible: Inicio tiene que estarlo ya, o asoma Wi-Fi
        // se desplaza si no cabe: letra grande o pantalla baja
        let sw = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
        sw.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        sw.set_propagate_natural_height(true);
        sw.add(&home.root);
        sw.show_all();
        root.add_named(&sw, "home");
        let mut views = pages::all(&on_cmd);
        views.extend(pages::tools(&on_cmd));
        views.extend(pages::dev(&on_cmd));
        views.extend(pages::dev2(&on_cmd));
        views.extend(pages::dev4(&on_cmd));
        views.extend(pages::presence(&on_cmd));
        views.extend(pages::notifs(&on_cmd));
        views.extend(pages::record(&on_cmd));
        for (key, v) in &views {
            v.root().show_all();
            root.add_named(v.root(), key);
        }
        Self {
            root,
            home,
            views,
            on_cmd,
            page: RefCell::new("home".into()),
        }
    }

    pub fn on_cmd(&self, f: impl Fn(Cmd) + 'static) {
        *self.on_cmd.borrow_mut() = Box::new(f);
    }

    /// Muestra `page` si tiene vista; si no, Inicio. Devuelve la página mostrada.
    pub fn go(&self, page: &str) -> String {
        // GitHub vive dentro de Proyectos
        let page = if page == "github" { "projects" } else { page };
        let destino = if self.root.child_by_name(page).is_some() {
            page
        } else {
            "home"
        };
        if let Some(v) = self.view() {
            v.leave();
        }
        self.root.set_visible_child_name(destino);
        *self.page.borrow_mut() = destino.into();
        if let Some(v) = self.view() {
            v.enter();
        }
        destino.into()
    }

    pub fn page(&self) -> String {
        self.page.borrow().clone()
    }

    /// Vista de la página abierta; `None` en Inicio.
    fn view(&self) -> Option<&dyn View> {
        let page = self.page.borrow();
        let found = self.views.iter().find(|(k, _)| *k == page.as_str())?;
        Some(found.1.as_ref())
    }

    /// ¿La página abierta espera una confirmación?
    pub fn waiting(&self) -> bool {
        self.view().is_some_and(|v| v.waiting())
    }

    /// Refresco de cada tic mientras el panel está abierto.
    pub fn render(&self, c: &LiveCtx) {
        if let Some(v) = self.view() {
            pages::set_clock(v, c);
            return v.render(c);
        }
        self.home.render(c);
    }
}

impl Default for Panel {
    fn default() -> Self {
        Self::new()
    }
}
