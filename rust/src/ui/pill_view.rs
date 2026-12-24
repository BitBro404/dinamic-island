//! Vista compacta, tarjeta y alarma: construcción y relleno de widgets (espejo de `ui/pill_view.py`).

use crate::events::Notice;
use crate::ui::bubbles::Activity;
use crate::ui::draw::{PrivacyDots, WeatherIcon};
use crate::ui::style::BUB_MAX;
use crate::services::media::MediaNow;
use crate::ui::widgets::{button, icon_image, icon_name, label, set_accent, set_class, Art};
use gtk::glib::Propagation;
use gtk::gdk_pixbuf::Pixbuf;
use gtk::pango::EllipsizeMode;
use gtk::prelude::*;
use gtk::{
    gdk, Align, Box as GBox, Button, EventBox, Image, Label, LevelBar, Orientation, Separator,
    Stack, Widget,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

type CardParts = (
    Image,
    Art,
    Stack,
    Label,
    Label,
    Label,
    Label,
    Rc<RefCell<(f64, f64, f64)>>,
    Button,
);
type BubbleClick = Rc<RefCell<Box<dyn Fn(usize)>>>;
/// Orden del reproductor («Previous», «PlayPause», «Next») u «Open» para abrir Inicio.
pub type MediaCallback = Rc<RefCell<Box<dyn Fn(&'static str)>>>;
type Callback = Rc<RefCell<Box<dyn Fn()>>>;
/// La isla en reposo: hora, fecha y clima, siempre a la vista.
#[derive(Debug, Clone, Default)]
pub struct IdleSpec {
    pub time: String,
    pub date: String,
    /// Tipo de cielo y temperatura.
    pub weather: Option<(String, f64)>,
    pub unread: bool,
    /// Cámara, micrófono y novedades de desarrollo.
    pub dots: (bool, bool, bool),
}

/// Aviso corto: hora, icono, texto o nivel y un dato a la derecha.
#[derive(Debug, Clone, Default)]
pub struct NoteSpec {
    pub time: String,
    pub icon: String,
    pub accent: Option<String>,
    pub text: String,
    pub level: Option<f64>,
    pub right: String,
    pub right_accent: Option<String>,
}

struct Idle {
    area: GBox,
    time: Label,
    date: Label,
    temp: Label,
    seps: [Separator; 2],
    weather: WeatherIcon,
    unread: Image,
    dots: PrivacyDots,
}

/// Lo que crece al pasar el ratón por la burbuja de la música: título y controles.
struct Peek {
    area: GBox,
    info: GBox,
    art: Art,
    title: Label,
    artist: Label,
    play: Image,
    on_media: MediaCallback,
}

struct Note {
    area: GBox,
    time: Label,
    icon: Image,
    center: Stack,
    text: Label,
    level: LevelBar,
    right: Label,
}

/// Anterior, pausa y siguiente; devuelve el icono del botón central.
pub fn media_buttons(row: &GBox, cb: &MediaCallback) -> Image {
    let play = Image::new();
    for (img, cmd, tip) in [
        (icon_image("media-skip-backward-symbolic", 0), "Previous", "Anterior"),
        (play.clone(), "PlayPause", "Pausar o reanudar"),
        (icon_image("media-skip-forward-symbolic", 0), "Next", "Siguiente"),
    ] {
        let b = button("ctrl", None, Some(tip));
        b.add(&img);
        let cb = cb.clone();
        b.connect_clicked(move |_| (cb.borrow())(cmd));
        row.pack_start(&b, false, false, 0);
    }
    play
}

pub fn set_play_icon(img: &Image, playing: bool) {
    let name = if playing {
        "media-playback-pause-symbolic"
    } else {
        "media-playback-start-symbolic"
    };
    img.set_from_icon_name(Some(&icon_name(name)), gtk::IconSize::LargeToolbar);
}

/// En un borde lateral cada dato va en su renglón, con el texto derecho.
pub fn stacked(text: &str) -> String {
    text.replace([':', ' '], "\n")
}

/// Burbujas al lado de la píldora; hasta `BUB_MAX` actividades y una «+N».
pub struct BubbleBar {
    pub area: GBox,
    slots: Vec<Stack>,
    icons: Vec<Image>,
    arts: Vec<Art>,
    counts: Vec<Label>,
    /// Icono pequeño con un texto debajo (el % de un agente).
    badges: Vec<(Image, Label)>,
    click: BubbleClick,
    vertical: Cell<bool>,
    /// Lo último que se pintó: burbujas, carátula y orientación.
    shown: RefCell<Option<Shown>>,
}

type Shown = (Vec<Activity>, Option<Pixbuf>, bool);

impl BubbleBar {
    pub fn new() -> Self {
        let area = GBox::new(Orientation::Horizontal, crate::ui::style::BUB_GAP);
        area.set_no_show_all(true);
        let click: BubbleClick = Rc::new(RefCell::new(Box::new(|_| {})));
        let mut me = Self {
            area,
            slots: Vec::new(),
            icons: Vec::new(),
            arts: Vec::new(),
            counts: Vec::new(),
            badges: Vec::new(),
            click,
            vertical: Cell::new(false),
            shown: RefCell::new(None),
        };
        for i in 0..=BUB_MAX {
            let st = Stack::new();
            st.set_size_request(crate::ui::style::BUB, crate::ui::style::BUB);
            st.set_halign(Align::Center);
            st.set_valign(Align::Center);
            st.set_no_show_all(true);
            let img = Image::new();
            let art = Art::new(24, 12);
            art.area.set_halign(Align::Center);
            let count = Label::new(None);
            count.style_context().add_class("bub-count");
            st.add_named(&img, "icon");
            st.add_named(&art.area, "art");
            st.add_named(&count, "count");
            let b_img = Image::new();
            b_img.set_pixel_size(14);
            let b_txt = Label::new(None);
            b_txt.style_context().add_class("bub-pct");
            let b_box = GBox::new(Orientation::Vertical, 0);
            b_box.set_valign(Align::Center);
            b_box.pack_start(&b_img, false, false, 0);
            b_box.pack_start(&b_txt, false, false, 0);
            b_box.show_all();
            st.add_named(&b_box, "badge");
            for w in [
                img.upcast_ref::<Widget>().clone(),
                art.area.clone().upcast(),
                count.clone().upcast(),
            ] {
                w.show();
            }
            let cb = me.click.clone();
            st.add_events(gdk::EventMask::BUTTON_RELEASE_MASK);
            st.connect_button_release_event(move |_, e| {
                if e.button() == 1 {
                    (cb.borrow())(i);
                    return Propagation::Stop;
                }
                Propagation::Proceed
            });
            me.area.pack_start(&st, false, false, 0);
            me.slots.push(st);
            me.icons.push(img);
            me.arts.push(art);
            me.counts.push(count);
            me.badges.push((b_img, b_txt));
        }
        me
    }

    pub fn on_click<F: Fn(usize) + 'static>(&self, cb: F) {
        *self.click.borrow_mut() = Box::new(cb);
    }

    pub fn set_vertical(&self, v: bool) {
        if self.vertical.get() == v {
            return;
        }
        self.vertical.set(v);
        self.area.set_orientation(if v {
            Orientation::Vertical
        } else {
            Orientation::Horizontal
        });
        self.area
            .set_margin_top(if v { crate::ui::style::BUB_GAP } else { 0 });
        self.area
            .set_margin_start(if v { 0 } else { crate::ui::style::BUB_GAP });
    }

    /// Actualiza las burbujas visibles y devuelve cuántas hay (para calcular el tamaño).
    pub fn set_activities(&self, acts: &[Activity], art: Option<&Pixbuf>) -> usize {
        // se llama cada segundo: buscar los mismos iconos obligaría a repintar la isla
        let now = (acts.to_vec(), art.cloned(), self.vertical.get());
        if self.shown.borrow().as_ref() == Some(&now) {
            return acts.len();
        }
        self.shown.replace(Some(now));
        for i in 0..self.slots.len() {
            let st = &self.slots[i];
            if i >= acts.len() {
                st.hide();
                continue;
            }
            let a = &acts[i];
            if let Some(t) = &a.badge {
                // icono y texto: se sabe de quién es y cuánto lleva
                let (img, txt) = &self.badges[i];
                let name = a.icon.as_deref().unwrap_or("dialog-information-symbolic");
                img.set_from_icon_name(Some(&crate::ui::widgets::icon_name(name)), gtk::IconSize::Menu);
                img.set_pixel_size(14);
                set_accent(img, a.accent.as_deref());
                txt.set_text(t);
                st.set_visible_child_name("badge");
            } else if let Some(n) = a.count {
                self.counts[i].set_text(&format!("+{n}"));
                st.set_visible_child_name("count");
            } else if a.art {
                self.arts[i].set_pixbuf(art.cloned());
                st.set_visible_child_name("art");
            } else {
                let name = a.icon.as_deref().unwrap_or("dialog-information-symbolic");
                self.icons[i].set_from_icon_name(
                    Some(&crate::ui::widgets::icon_name(name)),
                    gtk::IconSize::Menu,
                );
                set_accent(&self.icons[i], a.accent.as_deref());
                st.set_visible_child_name("icon");
            }
            let tip = crate::ui::bubbles::bubble_tip(a);
            st.set_tooltip_text(if tip.is_empty() { None } else { Some(&tip) });
            st.show();
        }
        self.area.set_visible(!acts.is_empty());
        if self.vertical.get() {
            self.area.set_margin_top(if acts.is_empty() {
                0
            } else {
                crate::ui::style::BUB_GAP
            });
        } else {
            self.area.set_margin_start(if acts.is_empty() {
                0
            } else {
                crate::ui::style::BUB_GAP
            });
        }
        acts.len()
    }
}

impl Default for BubbleBar {
    fn default() -> Self {
        Self::new()
    }
}

/// Píldora, tarjeta de aviso, alarma y burbujas de una ventana.
pub struct PillView {
    pub root: EventBox,
    outer: GBox,
    pub stack: Stack,
    pub bubbles: BubbleBar,
    idle: Idle,
    note: Note,
    k_icon: Image,
    #[allow(dead_code)]
    k_art: Art,
    k_left: Stack,
    k_app: Label,
    k_title: Label,
    k_body: Label,
    k_hint: Label,
    k_close: Button,
    pub card_rgb: Rc<RefCell<(f64, f64, f64)>>,
    a_sub: Label,
    vertical: Cell<bool>,
    on_close: Callback,
    on_ok: Callback,
    peek: Peek,
}

impl PillView {
    pub fn new() -> Self {
        let root = EventBox::new();
        root.set_visible_window(false);
        let stack = Stack::new();
        stack.set_hhomogeneous(false);
        stack.set_vhomogeneous(false);
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(150);
        let outer = GBox::new(Orientation::Horizontal, 0);
        outer.pack_start(&stack, false, false, 0);
        let bubbles = BubbleBar::new();
        outer.pack_start(&bubbles.area, false, false, 0);
        root.add(&outer);

        let on_close: Callback = Rc::new(RefCell::new(Box::new(|| {})));
        let on_ok: Callback = Rc::new(RefCell::new(Box::new(|| {})));
        let idle = Self::build_idle();
        let note = Self::build_note();
        let (card, k) = Self::build_card(&on_close);
        let (alert, a_sub, ok) = Self::build_alert();
        let cb = on_ok.clone();
        ok.connect_clicked(move |_| (cb.borrow())());

        stack.add_named(&idle.area, "compact");
        stack.add_named(&note.area, "note");
        stack.add_named(&GBox::new(Orientation::Horizontal, 0), "tab");
        let peek = Self::build_peek();
        stack.add_named(&peek.area, "media");
        stack.add_named(&card, "card");
        stack.add_named(&alert, "alert");
        Self {
            root,
            outer,
            stack,
            bubbles,
            idle,
            note,
            k_icon: k.0,
            k_art: k.1,
            k_left: k.2,
            k_app: k.3,
            k_title: k.4,
            k_body: k.5,
            k_hint: k.6,
            card_rgb: k.7,
            k_close: k.8,
            a_sub,
            vertical: Cell::new(false),
            on_close,
            on_ok,
            peek,
        }
    }

    pub fn on_close<F: Fn() + 'static>(&self, cb: F) {
        *self.on_close.borrow_mut() = Box::new(cb);
    }

    pub fn on_ok<F: Fn() + 'static>(&self, cb: F) {
        *self.on_ok.borrow_mut() = Box::new(cb);
    }

    fn build_idle() -> Idle {
        let area = GBox::new(Orientation::Horizontal, 10);
        area.set_halign(Align::Center);
        area.set_valign(Align::Center);
        area.set_margin_start(16);
        area.set_margin_end(16);
        let text = |cls: &str| {
            let lb = label("", Some(cls));
            lb.set_xalign(0.5);
            lb.set_ellipsize(EllipsizeMode::None);
            lb.set_justify(gtk::Justification::Center);
            lb
        };
        let (time, date, temp) = (text("b-time"), text("b-text"), text("b-text"));
        let weather = WeatherIcon::new(20, false);
        let unread = icon_image("preferences-system-notifications-symbolic", 16);
        set_accent(&unread, Some("red"));
        let dots = PrivacyDots::new();
        let sep = || {
            let s = Separator::new(Orientation::Horizontal);
            s.set_halign(Align::Center);
            s.style_context().add_class("b-sep");
            s
        };
        let seps = [sep(), sep()]; // solo en vertical
        let parts: [&Widget; 8] = [
            time.upcast_ref(),
            seps[0].upcast_ref(),
            date.upcast_ref(),
            seps[1].upcast_ref(),
            weather.area.upcast_ref(),
            temp.upcast_ref(),
            unread.upcast_ref(),
            dots.area.upcast_ref(),
        ];
        for w in parts {
            area.pack_start(w, false, false, 0);
        }
        for w in [parts[1], parts[3], parts[4], parts[5], parts[6], parts[7]] {
            w.set_no_show_all(true);
        }
        Idle {
            area,
            time,
            date,
            temp,
            seps,
            weather,
            unread,
            dots,
        }
    }

    fn build_peek() -> Peek {
        let on_media: MediaCallback = Rc::new(RefCell::new(Box::new(|_| {})));
        let area = GBox::new(Orientation::Horizontal, 8);
        area.set_valign(Align::Center);
        area.set_margin_start(14);
        area.set_margin_end(14);
        area.set_margin_top(8);
        area.set_margin_bottom(8);
        let info = GBox::new(Orientation::Horizontal, 10);
        let art = Art::new(40, 10);
        art.area.set_halign(Align::Center);
        let txt = GBox::new(Orientation::Vertical, 0);
        txt.set_valign(Align::Center);
        let (title, artist) = (label("", Some("subtitle")), label("", Some("artist")));
        txt.pack_start(&title, false, false, 0);
        txt.pack_start(&artist, false, false, 0);
        info.pack_start(&art.area, false, false, 0);
        info.pack_start(&txt, true, true, 0);
        let open = button("row", None, Some("Abrir Inicio"));
        open.add(&info);
        let cb = on_media.clone();
        open.connect_clicked(move |_| (cb.borrow())("Open"));
        area.pack_start(&open, true, true, 0);
        let row = GBox::new(Orientation::Horizontal, 0);
        row.set_halign(Align::Center);
        row.set_valign(Align::Center);
        let play = media_buttons(&row, &on_media);
        area.pack_start(&row, false, false, 0);
        Peek {
            area,
            info,
            art,
            title,
            artist,
            play,
            on_media,
        }
    }

    pub fn on_media(&self, f: impl Fn(&'static str) + 'static) {
        *self.peek.on_media.borrow_mut() = Box::new(f);
    }

    pub fn media(&self, m: &MediaNow, art: Option<&Pixbuf>) {
        let p = &self.peek;
        p.art.set_pixbuf(art.cloned());
        p.title.set_text(&m.title);
        p.artist.set_text(&m.artist);
        set_play_icon(&p.play, m.playing);
    }

    fn build_note() -> Note {
        let area = GBox::new(Orientation::Horizontal, 9);
        area.set_margin_start(16);
        area.set_margin_end(16);
        let time = label("", Some("c-time"));
        time.set_ellipsize(EllipsizeMode::None);
        let icon = Image::new();
        let center = Stack::new();
        center.set_hexpand(true);
        let text = label("", Some("c-text"));
        let level = LevelBar::new();
        level.set_min_value(0.0);
        level.set_max_value(1.0);
        level.set_valign(Align::Center);
        for off in ["low", "high", "full"] {
            level.remove_offset_value(Some(off));
        }
        center.add_named(&text, "label");
        center.add_named(&level, "level");
        let right = label("", Some("c-text"));
        right.set_xalign(1.0);
        right.set_ellipsize(EllipsizeMode::None);
        right.set_no_show_all(true);
        area.pack_start(&time, false, false, 0);
        area.pack_start(&icon, false, false, 0);
        area.pack_start(&center, true, true, 0);
        area.pack_end(&right, false, false, 0);
        Note {
            area,
            time,
            icon,
            center,
            text,
            level,
            right,
        }
    }

    fn build_card(on_close: &Rc<RefCell<Box<dyn Fn()>>>) -> (GBox, CardParts) {
        let bx = GBox::new(Orientation::Horizontal, 12);
        bx.set_margin_start(14);
        bx.set_margin_end(18);
        bx.set_margin_top(12);
        bx.set_margin_bottom(12);
        let left = Stack::new();
        left.set_valign(Align::Center);
        let icon = Image::new();
        icon.set_pixel_size(30);
        let art = Art::new(42, 10);
        left.add_named(&icon, "icon");
        left.add_named(&art.area, "art");
        bx.pack_start(&left, false, false, 0);
        let txt = GBox::new(Orientation::Vertical, 1);
        txt.set_valign(Align::Center);
        let app = crate::ui::widgets::label("", Some("dim small"));
        let title = crate::ui::widgets::label("", Some("subtitle"));
        let body = crate::ui::widgets::label("", Some("artist"));
        body.set_line_wrap(true);
        body.set_line_wrap_mode(gtk::pango::WrapMode::WordChar);
        body.set_lines(2);
        let hint = crate::ui::widgets::label("Clic para abrir", Some("time-small"));
        hint.set_no_show_all(true);
        for w in [&app, &title, &body, &hint] {
            txt.pack_start(w, false, false, 0);
        }
        bx.pack_start(&txt, true, true, 0);
        let close = crate::ui::widgets::button("close", None, Some("Cerrar"));
        close.add(&icon_image("window-close-symbolic", 12));
        close.set_valign(Align::Start);
        let cb = on_close.clone();
        close.connect_clicked(move |_| (cb.borrow())());
        bx.pack_end(&close, false, false, 0);
        (
            bx,
            (
                icon,
                art,
                left,
                app,
                title,
                body,
                hint,
                Rc::new(RefCell::new((0.35, 0.45, 0.95))),
                close,
            ),
        )
    }

    fn build_alert() -> (GBox, Label, Button) {
        let bx = GBox::new(Orientation::Horizontal, 12);
        bx.set_margin_start(18);
        bx.set_margin_end(14);
        let ic = icon_image("alarm-symbolic", 24);
        set_accent(&ic, Some("orange"));
        bx.pack_start(&ic, false, false, 0);
        let txt = GBox::new(Orientation::Vertical, 0);
        txt.set_valign(Align::Center);
        txt.pack_start(
            &crate::ui::widgets::label("¡Tiempo cumplido!", Some("title")),
            false,
            false,
            0,
        );
        let sub = crate::ui::widgets::label("", Some("artist"));
        txt.pack_start(&sub, false, false, 0);
        bx.pack_start(&txt, true, true, 0);
        let ok = crate::ui::widgets::button("chip", Some("OK"), None);
        ok.set_valign(Align::Center);
        bx.pack_end(&ok, false, false, 0);
        (bx, sub, ok)
    }

    pub fn set_vertical(&self, v: bool) {
        if self.vertical.get() == v {
            return;
        }
        self.vertical.set(v);
        let o = if v {
            Orientation::Vertical
        } else {
            Orientation::Horizontal
        };
        self.outer.set_orientation(o);
        self.bubbles.set_vertical(v);
        let bx = &self.idle.area;
        bx.set_orientation(o);
        bx.set_spacing(if v { 5 } else { 10 });
        bx.set_margin_start(if v { 0 } else { 16 });
        bx.set_margin_end(if v { 0 } else { 16 });
        bx.set_margin_top(if v { 14 } else { 0 });
        bx.set_margin_bottom(if v { 14 } else { 0 });
        set_class(bx, "side", v);
        self.peek.area.set_orientation(o);
        self.peek.info.set_orientation(o);
    }

    /// Rellena la base: hora, fecha, clima, avisos sin leer y puntos de privacidad.
    pub fn idle(&self, s: &IdleSpec) {
        let (i, v) = (&self.idle, self.vertical.get());
        let put = |lb: &Label, t: &str| lb.set_text(&if v { stacked(t) } else { t.to_string() });
        put(&i.time, &s.time);
        put(&i.date, &s.date);
        i.seps[0].set_visible(v);
        i.seps[1].set_visible(v && s.weather.is_some());
        i.weather.area.set_visible(s.weather.is_some());
        i.temp.set_visible(s.weather.is_some());
        if let Some((kind, temp)) = &s.weather {
            i.weather.set_kind(kind);
            i.temp
                .set_text(&format!("{temp:.0}°{}", if v { "" } else { "C" }));
        }
        i.unread.set_visible(s.unread);
        let (cam, mic, dev) = s.dots;
        i.dots.set_state(cam, mic, dev);
        i.dots.area.set_visible(cam || mic || dev);
    }

    pub fn note(&self, s: &NoteSpec) {
        let n = &self.note;
        n.time.set_text(&s.time);
        n.icon.set_from_icon_name(Some(&icon_name(&s.icon)), gtk::IconSize::Menu);
        set_accent(&n.icon, s.accent.as_deref());
        if let Some(level) = s.level {
            n.level.set_value(level.clamp(0.0, 1.0));
        } else {
            n.text.set_text(&s.text);
        }
        n.center
            .set_visible_child_name(if s.level.is_some() { "level" } else { "label" });
        n.right.set_text(&s.right);
        set_accent(&n.right, s.right_accent.as_deref());
        n.right.set_visible(!s.right.is_empty());
    }

    pub fn card(&self, ev: &Notice, now: &str, hold: bool) {
        // la imagen del aviso (foto, miniatura) va en el hueco de la portada, recortada en cuadrado
        let img = ev.image.as_deref().and_then(|p| gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(p, 168, 168, true).ok()).map(|pb| {
            let s = pb.width().min(pb.height());
            pb.new_subpixbuf((pb.width() - s) / 2, (pb.height() - s) / 2, s, s)
        });
        if let Some(pb) = img {
            self.k_art.set_pixbuf(Some(pb));
            self.k_left.set_visible_child_name("art");
        } else if let Some(icon) = ev.icon.as_deref() {
            self.k_icon.set_from_icon_name(
                Some(&crate::ui::widgets::icon_name(icon)),
                gtk::IconSize::Dialog,
            );
            self.k_left.set_visible_child_name("icon");
        }
        let app = format!("{}  ·  {}", ev.app.as_deref().unwrap_or(""), now)
            .trim_start_matches(" ·")
            .to_string();
        self.k_app.set_text(&app);
        let title = ev.title.as_deref().unwrap_or("");
        self.k_title.set_text(title);
        let body = ev.body.as_deref().unwrap_or("");
        self.k_body.set_text(body);
        self.k_body.set_visible(!body.is_empty());
        self.k_body.set_lines(if hold { 10 } else { 2 });
        self.k_hint
            .set_visible(hold && ev.action != crate::events::Action::None);
        let rgb =
            crate::ui::paint::card_color(ev.app.as_deref().unwrap_or(""), ev.accent.as_deref());
        *self.card_rgb.borrow_mut() = rgb;
    }

    pub fn alert(&self, sub: &str) {
        self.a_sub.set_text(sub);
    }

    /// Sitio para las esquinas cóncavas o la sombra (izq, arr, der, abj).
    pub fn set_pad(&self, (l, t, r, b): (i32, i32, i32, i32)) {
        self.outer.set_margin_start(l);
        self.outer.set_margin_top(t);
        self.outer.set_margin_end(r);
        self.outer.set_margin_bottom(b);
    }

    /// ¿El punto de la ventana cae en la × de la tarjeta?
    pub fn over_close(&self, win: &gtk::Window, x: f64, y: f64) -> bool {
        let a = self.k_close.allocation();
        self.k_close
            .translate_coordinates(win, 0, 0)
            .is_some_and(|(cx, cy)| {
                (cx..cx + a.width()).contains(&(x as i32))
                    && (cy..cy + a.height()).contains(&(y as i32))
            })
    }

    pub fn show(&self, name: &str) {
        self.stack.set_visible_child_name(name);
    }

    /// Tamaño de la raya de la pestaña, para que las burbujas queden a su lado y no encima.
    pub fn set_tab_size(&self, w: i32, h: i32) {
        if let Some(tab) = self.stack.child_by_name("tab") {
            tab.set_size_request(w, h);
        }
    }

    /// Altura natural de una vista para un ancho dado (`_natural` del original).
    pub fn natural_height(&self, name: &str, width: i32) -> i32 {
        let Some(child) = self.stack.child_by_name(name) else {
            return crate::ui::style::H;
        };
        child.preferred_height_for_width(width).1
    }

    pub fn natural_width(&self, name: &str) -> i32 {
        self.stack
            .child_by_name(name)
            .map_or(130, |c| c.preferred_width().1)
    }
}

impl Default for PillView {
    fn default() -> Self {
        Self::new()
    }
}
