//! Páginas de red y sistema del panel. Cada una se pinta desde su estado puro de `pages`.

use crate::fmt::hm;
use crate::pages::data::*;
use crate::pages::format::*;
use crate::pages::states::*;
use crate::pages::{tool_visible, Page, FEATURES, TOOLS};
use crate::panel::ui::{plain, OnCmd};
use crate::panel::Cmd;
use crate::ui::bars::{self, Bar};
use crate::ui::draw::Spark;
use crate::ui::paint::paint_body;
use crate::ui::font;
use crate::ui::skins::{self, notch_path, round_path, skin_for, THEMES};
use crate::ui::widgets::{button, icon_image, label, set_accent, set_class};
use gtk::gio;
use gtk::prelude::*;
use gtk::{Align, Label, Orientation, PolicyType, Switch, Widget};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

const BLUE: (f64, f64, f64) = (0.04, 0.52, 1.0);
const GREEN: (f64, f64, f64) = (0.19, 0.82, 0.35);
const PURPLE: (f64, f64, f64) = (0.75, 0.35, 0.95);
const ORANGE: (f64, f64, f64) = (1.0, 0.62, 0.04);

/// Funciones que esta versión ya tiene: las demás llegan con su página.
// shortcut: lista a mano, quitarla cuando estén portadas todas
const READY: [&str; 32] = [
    "tab_hide", "clock24", "audio", "privacy", "bt_bubble", "weather", "sysmon", "mem_relief", "netmon", "downloads",
    "reminders", "day_tasks", "clickup", "meetings", "fx", "agents", "agent_wait", "servers", "ports", "containers", "devclip", "context", "units", "disk", "hosts", "git", "github", "deploys", "ci", "long_cmd", "ms", "presence",
];

/// Lo que el panel necesita de una página.
pub trait View {
    fn root(&self) -> &gtk::Box;
    fn clock(&self) -> &Label;
    fn render(&self, c: &LiveCtx);
    /// Se abrió la página.
    fn enter(&self) {}
    /// Se cerró el panel o se cambió de página.
    fn leave(&self) {}
    /// Espera una confirmación: el panel tarda más en cerrarse.
    fn waiting(&self) -> bool {
        false
    }
}

pub fn all(cmd: &OnCmd) -> Vec<(&'static str, Box<dyn View>)> {
    vec![
        ("wifi", Box::new(WifiView::new(cmd))),
        ("bt", Box::new(BtView::new(cmd))),
        ("network", Box::new(NetworkView::new(cmd))),
        ("system", Box::new(SystemView::new(cmd))),
        ("usb", Box::new(UsbView::new(cmd))),
        ("power", Box::new(PowerView::new(cmd))),
        ("downloads", Box::new(DownloadsView::new(cmd))),
        ("more", Box::new(MoreView::new(cmd))),
        ("themes", Box::new(ThemesView::new(cmd))),
    ]
}

fn send(cmd: &OnCmd, c: Cmd) {
    (cmd.borrow())(c);
}

/// Caja de una página con su cabecera: volver, título, hora y un control opcional a la derecha.
struct Frame {
    root: gtk::Box,
    clock: Label,
}

impl Frame {
    fn new(cmd: &OnCmd, title: &str, back: &'static str, right: Option<&Widget>) -> Self {
        let root = gtk::Box::new(Orientation::Vertical, 8);
        root.set_margin_start(16);
        root.set_margin_end(16);
        root.set_margin_top(12);
        root.set_margin_bottom(14);
        let head = gtk::Box::new(Orientation::Horizontal, 6);
        let prev = icon_button("go-previous-symbolic", "Volver", cmd, Cmd::Go(back));
        head.pack_start(&prev, false, false, 0);
        head.pack_start(&label(title, Some("title")), true, true, 0);
        let clock = plain("", "c-time");
        if let Some(w) = right {
            w.set_valign(Align::Center);
            head.pack_end(w, false, false, 0);
        }
        head.pack_end(&clock, false, false, 4);
        root.pack_start(&head, false, false, 0);
        Self { root, clock }
    }

    fn add(&self, w: &impl IsA<Widget>) {
        self.root.pack_start(w, false, false, 0);
    }
}

fn vbox(spacing: i32) -> gtk::Box {
    gtk::Box::new(Orientation::Vertical, spacing)
}

fn scroller(child: &impl IsA<Widget>, max: i32) -> gtk::ScrolledWindow {
    let sw = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
    sw.set_policy(PolicyType::Never, PolicyType::Automatic);
    sw.set_propagate_natural_height(true);
    sw.set_max_content_height(max);
    sw.add(child);
    sw
}

fn cmd_button(cls: &str, text: &str, cmd: &OnCmd, c: Cmd) -> gtk::Button {
    let b = button(cls, Some(text), None);
    let cmd = cmd.clone();
    b.connect_clicked(move |_| send(&cmd, c.clone()));
    b
}

fn icon_button(icon: &str, tip: &str, cmd: &OnCmd, c: Cmd) -> gtk::Button {
    let b = button("ctrl", None, Some(tip));
    b.add(&icon_image(icon, 0));
    let cmd = cmd.clone();
    b.connect_clicked(move |_| send(&cmd, c.clone()));
    b
}

/// Interruptor que distingue el clic del usuario del estado que llega del sistema.
struct Toggle {
    sw: Switch,
    lock: Rc<Cell<bool>>,
}

impl Toggle {
    fn new(f: impl Fn(bool) + 'static) -> Self {
        let sw = Switch::new();
        sw.set_valign(Align::Center);
        let lock = Rc::new(Cell::new(false));
        let l = lock.clone();
        sw.connect_active_notify(move |s| {
            if !l.get() {
                f(s.is_active());
            }
        });
        Self { sw, lock }
    }

    fn set(&self, on: bool) {
        self.lock.set(true);
        self.sw.set_active(on);
        self.lock.set(false);
    }
}

/// Fila de lista: icono, título, subtítulo, clic opcional y un control al final.
/// Cambia el icono de una fila por la miniatura de `path` (recortada en cuadrado y redondeada).
fn with_thumb(row: &gtk::Box, path: &str) {
    let Ok(pb) = gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(path, 96, 96, true) else { return };
    let s = pb.width().min(pb.height());
    let pb = pb.new_subpixbuf((pb.width() - s) / 2, (pb.height() - s) / 2, s, s);
    fn first_image(w: &Widget) -> Option<gtk::Image> {
        if let Ok(i) = w.clone().downcast::<gtk::Image>() {
            return Some(i);
        }
        w.downcast_ref::<gtk::Container>()?.children().iter().find_map(first_image)
    }
    let Some(img) = first_image(row.upcast_ref()) else { return };
    let Some(parent) = img.parent().and_then(|p| p.downcast::<gtk::Box>().ok()) else { return };
    let art = crate::ui::widgets::Art::new(28, 7);
    art.set_pixbuf(Some(pb));
    parent.remove(&img);
    parent.pack_start(&art.area, false, false, 0);
    parent.reorder_child(&art.area, 0);
}

/// Ruedita girando y un texto: algo está en curso (git o GitHub).
fn working(text: &str) -> gtk::Box {
    let b = gtk::Box::new(Orientation::Horizontal, 6);
    b.set_valign(Align::Center);
    let sp = gtk::Spinner::new();
    sp.set_size_request(16, 16);
    sp.start();
    b.pack_start(&sp, false, false, 0);
    if !text.is_empty() {
        b.pack_start(&label(text, Some("dim small")), false, false, 0);
    }
    b.set_tooltip_text(Some(if text.is_empty() { "Trabajando…" } else { text }));
    b
}

fn row(
    icon: &str,
    title: &str,
    sub: &str,
    accent: Option<&str>,
    on_click: Option<Box<dyn Fn()>>,
    extra: Option<&Widget>,
) -> gtk::Box {
    let inner = gtk::Box::new(Orientation::Horizontal, 10);
    inner.pack_start(&icon_image(icon, 24), false, false, 0);
    let txt = vbox(0);
    txt.set_valign(Align::Center);
    txt.pack_start(&label(title, Some("subtitle")), false, false, 0);
    let s = label(sub, Some("dim"));
    set_accent(&s, accent);
    txt.pack_start(&s, false, false, 0);
    inner.pack_start(&txt, true, true, 0);
    let area = gtk::Box::new(Orientation::Horizontal, 4);
    match on_click {
        Some(f) => {
            let b = button("row", None, None);
            b.add(&inner);
            b.connect_clicked(move |_| f());
            area.pack_start(&b, true, true, 0);
        }
        None => {
            inner.set_margin_start(8);
            inner.set_margin_top(6);
            inner.set_margin_bottom(6);
            area.pack_start(&inner, true, true, 0);
        }
    }
    if let Some(w) = extra {
        w.set_valign(Align::Center);
        area.pack_end(w, false, false, 0);
    }
    area
}

/// Lista que solo se rehace si cambia lo que enseña: rehacerla a mitad de un clic lo perdería.
struct List<T> {
    area: gtk::Box,
    shown: RefCell<Option<T>>,
}

impl<T: PartialEq> List<T> {
    fn new(spacing: i32) -> Self {
        Self {
            area: vbox(spacing),
            shown: RefCell::new(None),
        }
    }

    fn fill(&self, data: T, build: impl Fn(&T, &dyn Fn(&Widget))) {
        if self.shown.borrow().as_ref() == Some(&data) {
            return;
        }
        for w in self.area.children() {
            self.area.remove(&w);
        }
        build(&data, &|w| self.area.pack_start(w, false, false, 0));
        self.area.show_all();
        *self.shown.borrow_mut() = Some(data);
    }
}

fn empty(text: &str) -> Widget {
    let lb = label(text, Some("dim"));
    lb.set_xalign(0.5);
    lb.set_margin_top(10);
    lb.set_margin_bottom(10);
    lb.upcast()
}

fn foot(buttons: &[gtk::Button]) -> gtk::Box {
    let b = gtk::Box::new(Orientation::Horizontal, 6);
    for x in buttons {
        b.pack_end(x, false, false, 0);
    }
    b
}

/// Casilla con título, valor, detalle y gráfica.
struct Meter {
    area: gtk::Box,
    value: Label,
    sub: Label,
    spark: Spark,
}

impl Meter {
    fn new(title: &str, color: (f64, f64, f64), lo: f64, hi: f64) -> Self {
        let area = vbox(2);
        area.style_context().add_class("wtile");
        area.pack_start(&label(title, Some("dim small")), false, false, 0);
        let (value, sub) = (label("—", Some("title")), label("", Some("dim small")));
        let spark = Spark::new(color, lo, hi, 34);
        area.pack_start(&value, false, false, 0);
        area.pack_start(&sub, false, false, 0);
        area.pack_start(&spark.area, false, false, 0);
        Self { area, value, sub, spark }
    }
}

fn meters(items: &[&Meter]) -> gtk::Box {
    let b = gtk::Box::new(Orientation::Horizontal, 6);
    b.set_homogeneous(true);
    for m in items {
        b.pack_start(&m.area, true, true, 0);
    }
    b
}

macro_rules! frame {
    () => {
        fn root(&self) -> &gtk::Box {
            &self.frame.root
        }
        fn clock(&self) -> &Label {
            &self.frame.clock
        }
    };
}

struct WifiView {
    frame: Frame,
    cmd: OnCmd,
    toggle: Toggle,
    status: Label,
    list: List<(Vec<WifiNet>, String)>,
    ask: gtk::Box,
    entry: gtk::Entry,
    /// Red que espera contraseña, y la última que se intentó.
    target: Rc<RefCell<Option<WifiNet>>>,
    tried: Rc<RefCell<String>>,
    state: RefCell<WifiState>,
}

impl WifiView {
    fn new(cmd: &OnCmd) -> Self {
        let c = cmd.clone();
        let toggle = Toggle::new(move |_| send(&c, Cmd::Quick("wifi")));
        let frame = Frame::new(cmd, "Wi-Fi", "home", Some(toggle.sw.upcast_ref()));
        let status = label("", Some("dim"));
        frame.add(&status);
        let list = List::new(2);
        frame.add(&scroller(&list.area, 230));

        let ask = gtk::Box::new(Orientation::Horizontal, 6);
        let entry = gtk::Entry::new();
        entry.set_visibility(false);
        entry.set_input_purpose(gtk::InputPurpose::Password);
        ask.pack_start(&entry, true, true, 0);
        let ok = button("chip", Some("Conectar"), None);
        ask.pack_start(&ok, false, false, 0);
        ask.show_all();
        ask.set_no_show_all(true);
        ask.hide();
        frame.add(&ask);
        let target: Rc<RefCell<Option<WifiNet>>> = Rc::default();
        let tried: Rc<RefCell<String>> = Rc::default();
        let (c, t, a, last) = (cmd.clone(), target.clone(), ask.clone(), tried.clone());
        entry.connect_activate(move |e| {
            let text = e.text().to_string();
            if text.is_empty() {
                return;
            }
            if let Some(net) = t.take() {
                *last.borrow_mut() = net.ssid.clone();
                send(&c, Cmd::WifiConnect(net, Some(text)));
            }
            e.set_text("");
            a.hide();
        });
        let e = entry.clone();
        ok.connect_clicked(move |_| e.emit_activate());
        let (t, a) = (target.clone(), ask.clone());
        entry.connect_key_press_event(move |e, k| {
            if k.keyval() != gtk::gdk::keys::constants::Escape {
                return gtk::glib::Propagation::Proceed;
            }
            t.take();
            e.set_text("");
            a.hide();
            gtk::glib::Propagation::Stop
        });
        frame.add(&foot(&[
            cmd_button("chip", "Más ajustes", cmd, Cmd::Settings("wifi")),
            cmd_button("chip", "Buscar redes", cmd, Cmd::WifiScan),
        ]));
        Self {
            frame,
            cmd: cmd.clone(),
            toggle,
            status,
            list,
            ask,
            entry,
            target,
            tried,
            state: RefCell::default(),
        }
    }
}

impl View for WifiView {
    frame!();

    fn render(&self, c: &LiveCtx) {
        let mut s = self.state.borrow_mut();
        s.live(c);
        self.toggle.set(c.wifi.enabled);
        self.status.set_text(&s.status);
        set_accent(&self.status, (!c.wifi.error.is_empty()).then_some("red"));
        // con una clave guardada que ya no vale hay que volver a pedirla
        let wrong = c.wifi.error.contains("contraseña");
        self.list.fill((c.wifi.nets.clone(), format!("{}{wrong}", s.empty)), |(nets, _), add| {
            for (net, v) in nets.iter().zip(&s.rows) {
                let (cmd, net) = (self.cmd.clone(), net.clone());
                let (ask, entry) = (self.ask.clone(), self.entry.clone());
                let (target, tried) = (self.target.clone(), self.tried.clone());
                let hint = wifi_placeholder(&net.ssid);
                let click = move || {
                    if net.inuse {
                        return;
                    }
                    if net.secure && (!net.known || wrong && *tried.borrow() == net.ssid) {
                        target.replace(Some(net.clone()));
                        entry.set_placeholder_text(Some(&hint));
                        entry.set_text("");
                        ask.show();
                        return entry.grab_focus();
                    }
                    *tried.borrow_mut() = net.ssid.clone();
                    send(&cmd, Cmd::WifiConnect(net.clone(), None));
                };
                let lock = icon_image("network-wireless-encrypted-symbolic", 0);
                let extra = v.secure.then_some(lock.upcast_ref());
                let accent = v.connected.then_some("blue");
                add(row(&v.icon, &v.ssid, &v.sub, accent, Some(Box::new(click)), extra).upcast_ref());
            }
            if !s.empty.is_empty() {
                add(&empty(&s.empty));
            }
        });
    }

    fn enter(&self) {
        send(&self.cmd, Cmd::WifiScan);
    }

    fn leave(&self) {
        self.target.take();
        self.entry.set_text("");
        self.ask.hide();
    }
}

struct BtView {
    frame: Frame,
    cmd: OnCmd,
    toggle: Toggle,
    list: List<(Vec<BtDevice>, String)>,
    state: RefCell<BtState>,
}

impl BtView {
    fn new(cmd: &OnCmd) -> Self {
        let c = cmd.clone();
        let toggle = Toggle::new(move |_| send(&c, Cmd::Quick("bt")));
        let frame = Frame::new(cmd, "Bluetooth", "home", Some(toggle.sw.upcast_ref()));
        let list = List::new(2);
        frame.add(&scroller(&list.area, 250));
        frame.add(&foot(&[cmd_button(
            "chip",
            "Añadir dispositivo",
            cmd,
            Cmd::Settings("bluetooth"),
        )]));
        Self {
            frame,
            cmd: cmd.clone(),
            toggle,
            list,
            state: RefCell::default(),
        }
    }
}

impl View for BtView {
    frame!();

    fn render(&self, c: &LiveCtx) {
        let mut s = self.state.borrow_mut();
        s.live(c);
        self.toggle.sw.set_sensitive(c.bt.available);
        self.toggle.set(c.bt.powered);
        let devices = if s.rows.is_empty() { Vec::new() } else { c.bt.devices.clone() };
        self.list.fill((devices, s.empty.clone()), |(devices, none), add| {
            for d in devices {
                let (cmd, path, on) = (self.cmd.clone(), d.path.clone(), !d.connected);
                let click = move || send(&cmd, Cmd::BtConnect(path.clone(), on));
                let accent = d.connected.then_some("blue");
                let sub = bt_device_sub(d, d.busy);
                add(row(&d.icon, &d.name, &sub, accent, Some(Box::new(click)), None).upcast_ref());
            }
            if !none.is_empty() {
                add(&empty(none));
            }
        });
    }
}

struct NetworkView {
    frame: Frame,
    down: Meter,
    up: Meter,
    values: Vec<Label>,
}

impl NetworkView {
    fn new(cmd: &OnCmd) -> Self {
        let frame = Frame::new(cmd, "Red", "more", None);
        let down = Meter::new("↓ Bajada", GREEN, 0.0, 1.0);
        let up = Meter::new("↑ Subida", BLUE, 0.0, 1.0);
        for m in [&down, &up] {
            m.area.remove(&m.sub);
        }
        frame.add(&meters(&[&down, &up]));
        let values = net_rows(&NetInfo::default())
            .iter()
            .map(|(title, _)| {
                let r = gtk::Box::new(Orientation::Horizontal, 8);
                r.pack_start(&label(title, Some("dim")), false, false, 0);
                let v = label("", Some("subtitle"));
                v.set_xalign(1.0);
                r.pack_end(&v, true, true, 0);
                frame.add(&r);
                v
            })
            .collect();
        Self { frame, down, up, values }
    }
}

impl View for NetworkView {
    frame!();

    fn render(&self, c: &LiveCtx) {
        let n = &c.net;
        let all = n.down_series.iter().chain(&n.up_series);
        let peak = all.fold(64.0 * 1024.0, |a: f64, b| a.max(*b));
        let pairs = [(&self.down, &n.down_series, n.down), (&self.up, &n.up_series, n.up)];
        for (m, series, now) in pairs {
            m.value.set_text(&rate_or_dash(series, now));
            m.spark.set_values(series.clone(), None, Some(peak));
        }
        let accents = [
            n.online.map(|on| if on { "green" } else { "red" }),
            None,
            None,
            (!n.vpns.is_empty()).then_some("blue"),
        ];
        for ((lb, (_, text)), accent) in self.values.iter().zip(net_rows(n)).zip(accents) {
            lb.set_text(&text);
            set_accent(lb, accent);
        }
    }
}

struct SystemView {
    frame: Frame,
    cpu: Meter,
    ram: Meter,
    temp: Meter,
    top: List<Vec<(String, String, String)>>,
    state: RefCell<SystemState>,
    cmd: OnCmd,
    ops: List<(crate::pages::data::OpsInfo, [bool; 3])>,
    host_entry: gtk::Entry,
}

impl SystemView {
    fn new(cmd: &OnCmd) -> Self {
        let frame = Frame::new(cmd, "Sistema", "more", None);
        let cpu = Meter::new("CPU", BLUE, 0.0, 100.0);
        let ram = Meter::new("Memoria", PURPLE, 0.0, 100.0);
        let temp = Meter::new("Temperatura", ORANGE, 30.0, 100.0);
        frame.add(&meters(&[&cpu, &ram, &temp]));
        frame.add(&label(SYSTEM_SECTION, Some("section")));
        let top = List::new(4);
        frame.add(&top.area);
        let ops = List::new(2);
        frame.add(&scroller(&ops.area, 260));
        let host_entry = gtk::Entry::new();
        host_entry.set_placeholder_text(Some("Vigilar: https://api.x.com, db.local:5432 o una IP"));
        {
            let cmd = cmd.clone();
            host_entry.connect_activate(move |e| {
                let t = e.text().trim().to_string();
                if !t.is_empty() {
                    send(&cmd, Cmd::HostAdd(t));
                    e.set_text("");
                }
            });
        }
        host_entry.set_no_show_all(true);
        frame.add(&host_entry);
        frame.add(&foot(&[cmd_button("chip", "Monitor del sistema", cmd, Cmd::Monitor)]));
        Self {
            frame,
            cpu,
            ram,
            temp,
            top,
            state: RefCell::default(),
            cmd: cmd.clone(),
            ops,
            host_entry,
        }
    }
}

impl View for SystemView {
    frame!();

    fn render(&self, c: &LiveCtx) {
        let mut s = self.state.borrow_mut();
        s.live(c);
        let m = &c.sys;
        for (meter, value, sub, series) in [
            (&self.cpu, &s.cpu, &s.cpu_sub, &m.cpu_series),
            (&self.ram, &s.ram, &s.ram_sub, &m.ram_series),
            (&self.temp, &s.temp, &s.temp_sub, &m.temp_series),
        ] {
            meter.value.set_text(value);
            meter.sub.set_text(sub);
            meter.spark.set_values(series.clone(), None, None);
        }
        let on = |k: &str| c.features.iter().any(|(f, v)| *f == k && *v);
        let flags = [on("units"), on("disk"), on("hosts")];
        self.host_entry.set_visible(flags[2]);
        self.ops.fill((c.ops.clone(), flags), |(o, f), add| {
            if f[0] && !o.failed.is_empty() {
                add(label("SERVICIOS CAÍDOS", Some("section")).upcast_ref());
                for u in &o.failed {
                    let b = gtk::Box::new(Orientation::Horizontal, 4);
                    b.pack_start(&icon_button("utilities-terminal-symbolic", "Ver logs", &self.cmd, Cmd::UnitLogs(u.unit.clone(), u.user)), false, false, 0);
                    let tip = if u.user { "Reiniciar" } else { "Reiniciar (sudo te pide la contraseña en la terminal)" };
                    b.pack_start(&icon_button("view-refresh-symbolic", tip, &self.cmd, Cmd::UnitRestart(u.unit.clone(), u.user)), false, false, 0);
                    let name = u.unit.replace("\\x2d", "-");
                    let sub = format!("{} · {}", if u.user { "tuyo" } else { "del sistema" }, u.desc);
                    add(row("dialog-error-symbolic", name.trim_end_matches(".service"), &sub, Some("red"), None, Some(b.upcast_ref())).upcast_ref());
                }
            }
            if f[1] && !o.disks.is_empty() {
                add(label("DISCOS", Some("section")).upcast_ref());
                for d in &o.disks {
                    let sub = format!("{:.0} % usado · quedan {}", d.used_pct, crate::fmt::fmt_size(d.avail));
                    let accent = if d.used_pct >= 90.0 { Some("red") } else if d.used_pct >= 80.0 { Some("orange") } else { None };
                    add(row("drive-harddisk-symbolic", &d.mount, &sub, accent, None, None).upcast_ref());
                }
                if !o.heavy.is_empty() {
                    let big: Vec<String> = o.heavy.iter().take(4).map(|(n, b)| format!("{n} {}", crate::fmt::fmt_size(*b))).collect();
                    let l = label(&format!("Lo que más ocupa: {}", big.join(", ")), Some("dim small"));
                    l.set_line_wrap(true);
                    add(l.upcast_ref());
                }
            }
            if f[2] {
                add(label("HOSTS VIGILADOS", Some("section")).upcast_ref());
                for h in &o.hosts {
                    let rm = icon_button("window-close-symbolic", "Dejar de vigilar", &self.cmd, Cmd::HostDel(h.name.clone()));
                    let (sub, accent) = match (&h.ms, &h.error) {
                        _ if !h.checked => ("Comprobando…".to_string(), None),
                        (Some(ms), _) => (format!("responde · {ms:.0} ms"), Some("green")),
                        (None, e) => (format!("no responde · {}", e.as_deref().unwrap_or("")), Some(if h.down { "red" } else { "orange" })),
                    };
                    add(row("network-server-symbolic", &h.name, &sub, accent, None, Some(rm.upcast_ref())).upcast_ref());
                }
                if o.hosts.is_empty() {
                    add(&empty("Escribe abajo una web, host:puerto o IP"));
                }
                if !o.hint.is_empty() {
                    add(label(&o.hint, Some("dim small")).upcast_ref());
                }
            }
        });
        let busy = m.cpu_series.last().is_some_and(|v| *v > 90.0);
        set_accent(&self.cpu.value, busy.then_some("red"));
        let hot = match m.temp_series.last() {
            Some(t) if *t >= 90.0 => Some("red"),
            Some(t) if *t >= 80.0 => Some("orange"),
            _ => None,
        };
        set_accent(&self.temp.value, hot);
        self.top.fill(s.top.clone(), |top, add| {
            for (i, (name, ram, cpu)) in top.iter().enumerate() {
                let r = gtk::Box::new(Orientation::Horizontal, 8);
                r.pack_start(&label(name, Some("subtitle")), true, true, 0);
                r.pack_start(&plain(ram, "dim"), false, false, 0);
                let p = plain(cpu, "subtitle");
                p.set_xalign(1.0);
                p.set_size_request(48, -1);
                set_accent(&p, (m.top[i].1 >= 50.0).then_some("orange"));
                r.pack_start(&p, false, false, 0);
                add(r.upcast_ref());
            }
        });
    }
}

struct UsbView {
    frame: Frame,
    cmd: OnCmd,
    list: List<Vec<Drive>>,
}

impl UsbView {
    fn new(cmd: &OnCmd) -> Self {
        let frame = Frame::new(cmd, "USB", "home", None);
        let list = List::new(2);
        frame.add(&scroller(&list.area, 250));
        Self {
            frame,
            cmd: cmd.clone(),
            list,
        }
    }
}

impl View for UsbView {
    frame!();

    fn render(&self, c: &LiveCtx) {
        self.list.fill(c.drives.clone(), |drives, add| {
            for d in drives {
                let (cmd, id) = (self.cmd.clone(), d.id.clone());
                let click = move || send(&cmd, Cmd::OpenDrive(id.clone()));
                let eject = Cmd::Eject(d.id.clone());
                let out = icon_button("media-eject-symbolic", "Expulsar", &self.cmd, eject);
                let sub = usb_row_text(d.mounted);
                let click = Some(Box::new(click) as Box<dyn Fn()>);
                add(row(&d.icon, &d.name, &sub, None, click, Some(out.upcast_ref())).upcast_ref());
            }
            if drives.is_empty() {
                add(&empty(USB_EMPTY));
            }
        });
    }
}

struct PowerView {
    frame: Frame,
    buttons: Vec<(&'static str, gtk::Button, Label)>,
    hint: Label,
    state: Rc<RefCell<PowerState>>,
}

const POWER_ICONS: [(&str, &str); 5] = [
    ("lock", "system-lock-screen-symbolic"),
    ("logout", "system-log-out-symbolic"),
    ("suspend", "system-suspend-symbolic"),
    ("reboot", "system-reboot-symbolic"),
    ("off", "system-shutdown-symbolic"),
];

impl PowerView {
    fn new(cmd: &OnCmd) -> Self {
        let frame = Frame::new(cmd, "Energía", "home", None);
        let line = gtk::Box::new(Orientation::Horizontal, 8);
        line.set_halign(Align::Center);
        let hint = plain("", "dim small");
        hint.set_xalign(0.5);
        let state: Rc<RefCell<PowerState>> = Rc::default();
        let buttons: Vec<_> = POWER_ICONS
            .iter()
            .map(|(key, icon)| {
                let b = button("big", None, None);
                let inner = vbox(4);
                inner.pack_start(&icon_image(icon, 22), false, false, 0);
                let lb = plain(&state.borrow().label(key), "small");
                lb.set_xalign(0.5);
                inner.pack_start(&lb, false, false, 0);
                b.add(&inner);
                line.pack_start(&b, false, false, 0);
                (*key, b, lb)
            })
            .collect();
        for (key, b, _) in &buttons {
            let (cmd, state, all, hint, key) =
                (cmd.clone(), state.clone(), buttons.clone(), hint.clone(), *key);
            b.connect_clicked(move |_| {
                let now = gtk::glib::monotonic_time() as f64 / 1e6;
                let action = state.borrow_mut().click(key, now);
                Self::paint(&state.borrow(), &all, &hint);
                if let Some(a) = action {
                    send(&cmd, Cmd::Power(a));
                }
            });
        }
        frame.add(&line);
        frame.add(&hint);
        Self {
            frame,
            buttons,
            hint,
            state,
        }
    }

    fn paint(s: &PowerState, buttons: &[(&'static str, gtk::Button, Label)], hint: &Label) {
        for (key, b, lb) in buttons {
            set_class(b, "confirm", s.confirm == Some(*key));
            lb.set_text(&s.label(key));
        }
        hint.set_text(s.hint());
    }
}

impl View for PowerView {
    frame!();

    fn render(&self, _: &LiveCtx) {
        let mut s = self.state.borrow_mut();
        if let Some(key) = s.confirm {
            s.expire(key, gtk::glib::monotonic_time() as f64 / 1e6);
        }
        Self::paint(&s, &self.buttons, &self.hint);
    }

    fn leave(&self) {
        self.state.borrow_mut().on_collapse();
        Self::paint(&self.state.borrow(), &self.buttons, &self.hint);
    }

    fn waiting(&self) -> bool {
        self.state.borrow().waiting()
    }
}

/// Filas que enseña Descargas: en curso, detenidas y recientes, como (nombre, detalle, ruta).
type DownloadRows = [Vec<(String, String, String)>; 3];

struct DownloadsView {
    frame: Frame,
    cmd: OnCmd,
    /// No se sabe cuánto falta: la barra solo dice que algo está bajando.
    bar: Bar,
    list: List<DownloadRows>,
}

impl DownloadsView {
    fn new(cmd: &OnCmd) -> Self {
        let open = cmd_button("chip", "Abrir carpeta", cmd, Cmd::OpenDownloads);
        let frame = Frame::new(cmd, "Descargas", "more", Some(open.upcast_ref()));
        let bar = Bar::new(true);
        bar.set_value(None);
        bar.area().set_no_show_all(true);
        frame.add(bar.area());
        let list = List::new(2);
        frame.add(&scroller(&list.area, 400));
        Self {
            frame,
            cmd: cmd.clone(),
            bar,
            list,
        }
    }
}

/// Icono del tipo de archivo según su nombre.
fn file_icon(name: &str) -> String {
    let (kind, _) = gio::content_type_guess(Some(name), &[]);
    let icon = gio::content_type_get_symbolic_icon(&kind).downcast::<gio::ThemedIcon>();
    let first = icon.ok().and_then(|i| i.names().first().map(|n| n.to_string()));
    first.unwrap_or_else(|| "text-x-generic-symbolic".into())
}

impl View for DownloadsView {
    frame!();

    fn render(&self, c: &LiveCtx) {
        let d = &c.downloads;
        self.bar.area().set_visible(!d.active.is_empty());
        let rows = |list: &[DownloadRow], sub: &dyn Fn(&DownloadRow) -> String| {
            let one = |x: &DownloadRow| (x.name.clone(), sub(x), x.path.clone());
            list.iter().map(one).collect::<Vec<_>>()
        };
        let data = [
            rows(&d.active, &download_active_sub),
            rows(&d.stalled, &|x| download_stalled_sub(x, c.now)),
            rows(&d.recent, &|x| download_recent_sub(x, c.now)),
        ];
        self.list.fill(data, |[active, stalled, recent], add| {
            let head = |text: &str, first: bool| {
                let lb = label(text, Some("section"));
                lb.set_margin_top(if first { 0 } else { 6 });
                add(lb.upcast_ref());
            };
            let folder = |path: &str| {
                let show = Cmd::ShowFile(path.into());
                icon_button("folder-open-symbolic", "Mostrar en la carpeta", &self.cmd, show)
            };
            let arrow = "folder-download-symbolic";
            if !active.is_empty() {
                head(&download_header(active.len()), true);
            }
            for (name, sub, _) in active {
                add(row(arrow, name, sub, Some("blue"), None, None).upcast_ref());
            }
            if !stalled.is_empty() {
                head("DETENIDAS", active.is_empty());
            }
            for (name, sub, path) in stalled {
                add(row(arrow, name, sub, None, None, Some(folder(path).upcast_ref())).upcast_ref());
            }
            head("RECIENTES", active.is_empty() && stalled.is_empty());
            for (name, sub, path) in recent {
                let (cmd, file) = (self.cmd.clone(), path.clone());
                let click = move || send(&cmd, Cmd::OpenFile(file.clone()));
                let click = Some(Box::new(click) as Box<dyn Fn()>);
                let extra = folder(path);
                let icon = file_icon(name);
                add(row(&icon, name, sub, None, click, Some(extra.upcast_ref())).upcast_ref());
            }
            if recent.is_empty() {
                add(&empty(DOWNLOADS_EMPTY));
            }
        });
    }
}

/// Más: herramientas e interruptores de cada función.
struct MoreView {
    frame: Frame,
    tools: Vec<(&'static crate::pages::Tool, gtk::Button)>,
    switches: Vec<(&'static str, Toggle)>,
}

impl MoreView {
    fn new(cmd: &OnCmd) -> Self {
        let frame = Frame::new(cmd, "Más", "home", None);
        let body = vbox(8);
        body.pack_start(&label("HERRAMIENTAS", Some("section")), false, false, 0);
        // rejilla que salta de línea: en una sola fila las 9 no caben y empujan fuera los interruptores
        let grid = gtk::FlowBox::new();
        grid.set_selection_mode(gtk::SelectionMode::None);
        grid.set_min_children_per_line(5);
        grid.set_max_children_per_line(5);
        grid.set_homogeneous(true);
        grid.set_column_spacing(5);
        grid.set_row_spacing(5);
        let tools = TOOLS
            .iter()
            .map(|t| {
                let b = act_button(t.icon, t.text, t.tip, cmd, Cmd::Go(t.page));
                b.show_all();
                b.set_no_show_all(true);
                grid.add(&b);
                (t, b)
            })
            .collect();
        body.pack_start(&grid, false, false, 0);

        let head = label("FUNCIONES", Some("section"));
        head.set_margin_top(6);
        body.pack_start(&head, false, false, 0);
        let switches = FEATURES
            .iter()
            .filter(|f| READY.contains(&f.key))
            .map(|f| {
                let line = gtk::Box::new(Orientation::Horizontal, 10);
                let txt = vbox(0);
                txt.set_valign(Align::Center);
                txt.pack_start(&label(f.title, Some("subtitle")), false, false, 0);
                let desc = label(f.desc, Some("dim small"));
                desc.set_line_wrap(true);
                desc.set_lines(2);
                txt.pack_start(&desc, false, false, 0);
                line.pack_start(&txt, true, true, 0);
                let c = cmd.clone();
                let t = Toggle::new(move |on| send(&c, Cmd::Feature(f.key, on)));
                line.pack_end(&t.sw, false, false, 0);
                body.pack_start(&line, false, false, 0);
                (f.key, t)
            })
            .collect();
        frame.add(&scroller(&body, 420));
        Self {
            frame,
            tools,
            switches,
        }
    }
}

/// Tema, talla, barra de carga y burbujas de la isla escondida.
struct ThemesView {
    frame: Frame,
    /// Botones de cada apartado, en el orden de `render`.
    groups: [Vec<(&'static str, gtk::Button)>; 4],
    /// Primario y secundario.
    colors: [ColorPick; 2],
    font: FontPick,
    width: gtk::Scale,
    lock: Rc<Cell<bool>>,
    dark: Rc<Cell<bool>>,
}

/// Rejilla de opciones: una muestra opcional y el nombre debajo.
fn choices(
    body: &gtk::Box,
    title: &str,
    cols: usize,
    items: &[(&'static str, &'static str)],
    sample: impl Fn(&'static str) -> Option<Widget>,
    cmd: &OnCmd,
    to: fn(&'static str) -> Cmd,
) -> Vec<(&'static str, gtk::Button)> {
    body.pack_start(&label(title, Some("section")), false, false, 0);
    let grid = gtk::Grid::new();
    grid.set_column_homogeneous(true);
    grid.set_column_spacing(5);
    grid.set_row_spacing(5);
    let out = items
        .iter()
        .enumerate()
        .map(|(i, &(key, name))| {
            let b = button("look", None, Some(name));
            b.set_hexpand(true);
            let inner = vbox(4);
            inner.set_valign(Align::Center);
            if let Some(w) = sample(key) {
                inner.pack_start(&w, false, false, 0);
            }
            let lb = label(name, Some("time-small"));
            lb.set_xalign(0.5);
            inner.pack_start(&lb, false, false, 0);
            b.add(&inner);
            b.connect_clicked({
                let cmd = cmd.clone();
                move |_| send(&cmd, to(key))
            });
            grid.attach(&b, (i % cols) as i32, (i / cols) as i32, 1, 1);
            (key, b)
        })
        .collect();
    body.pack_start(&grid, false, false, 0);
    out
}

const PRIMARY: [(&str, &str); 8] = [
    ("Azul", "#60cdff"), ("Turquesa", "#4fd8c4"), ("Verde", "#30d158"), ("Amarillo", "#ffd60a"),
    ("Naranja", "#ff9f0a"), ("Rojo", "#ff6b60"), ("Rosa", "#ff8ac4"), ("Blanco", "#f5f5f7"),
];
const SECONDARY: [(&str, &str); 8] = [
    ("Negro", "#000000"), ("Azul noche", "#10233f"), ("Petróleo", "#0b3036"), ("Bosque", "#17321f"),
    ("Vino", "#3d1420"), ("Ciruela", "#321a45"), ("Arena", "#f1e9dc"), ("Claro", "#f5f5f7"),
];

/// Un color propio: muestras, «Del tema» o escrito en `#rrggbb`.
struct ColorPick {
    swatches: Vec<(&'static str, gtk::Button)>,
    theme: gtk::Button,
    entry: gtk::Entry,
}

impl ColorPick {
    fn new(body: &gtk::Box, title: &str, help: &'static str, colors: &[(&'static str, &'static str)], cmd: &OnCmd, to: fn(String) -> Cmd) -> Self {
        body.pack_start(&label(title, Some("section")), false, false, 0);
        let hint = label(help, Some("dim small"));
        body.pack_start(&hint, false, false, 0);
        let row = gtk::Box::new(Orientation::Horizontal, 2);
        row.set_homogeneous(true);
        let swatches = colors
            .iter()
            .map(|&(name, color)| {
                let b = button("look", None, Some(name));
                b.set_halign(Align::Center);
                let dot = gtk::DrawingArea::new();
                dot.set_size_request(20, 20);
                dot.connect_draw(move |_, cr| {
                    let (c, fg) = (skins::rgb(color), skins::current().fg);
                    cr.arc(10.0, 10.0, 9.0, 0.0, std::f64::consts::TAU);
                    cr.set_source_rgb(c.0, c.1, c.2);
                    let _ = cr.fill_preserve();
                    // filo: una muestra igual que el fondo también se ve
                    cr.set_source_rgba(fg.0, fg.1, fg.2, 0.5);
                    cr.set_line_width(1.0);
                    let _ = cr.stroke();
                    gtk::glib::Propagation::Stop
                });
                b.add(&dot);
                let cmd = cmd.clone();
                b.connect_clicked(move |_| send(&cmd, to(color.into())));
                row.pack_start(&b, false, false, 0);
                (color, b)
            })
            .collect();
        body.pack_start(&row, false, false, 0);

        let line = gtk::Box::new(Orientation::Horizontal, 8);
        let theme = button("chip", Some("Del tema"), None);
        let c = cmd.clone();
        theme.connect_clicked(move |_| send(&c, to(String::new())));
        line.pack_start(&theme, false, false, 0);
        let entry = gtk::Entry::new();
        entry.set_placeholder_text(Some("Otro: #3366ff"));
        entry.set_width_chars(12);
        entry.set_max_length(7);
        let (c, h) = (cmd.clone(), hint.clone());
        entry.connect_activate(move |e| match skins::parse(&e.text()) {
            Some(color) => send(&c, to(skins::hex(color))),
            None => {
                h.set_text("Ese color no vale. Escríbelo como #3366ff");
                set_class(&h, "red", true);
            }
        });
        line.pack_start(&entry, true, true, 0);
        body.pack_start(&line, false, false, 0);
        entry.connect_changed(move |_| {
            hint.set_text(help);
            set_class(&hint, "red", false);
        });
        Self { swatches, theme, entry }
    }

    fn render(&self, own: Option<skins::Rgb>) {
        let now = own.map(skins::hex).unwrap_or_default();
        for (color, b) in &self.swatches {
            set_class(b, "on", *color == now);
        }
        set_class(&self.theme, "on", now.is_empty());
        // mientras se escribe no se toca
        if !self.entry.has_focus() && self.entry.text() != now {
            self.entry.set_text(&now);
        }
    }
}

/// Letra: tamaño, grosor y cualquier fuente instalada.
struct FontPick {
    less: gtk::Button,
    more: gtk::Button,
    percent: gtk::Label,
    weights: Vec<gtk::Button>,
    theme: gtk::Button,
    now: gtk::Label,
}

impl FontPick {
    fn new(body: &gtk::Box, cmd: &OnCmd) -> Self {
        body.pack_start(&label("LETRA", Some("section")), false, false, 0);
        let line = gtk::Box::new(Orientation::Horizontal, 8);
        line.pack_start(&label("Tamaño", Some("subtitle")), true, true, 0);
        // botones y no una barra: el panel crece con cada cambio y se movería bajo el ratón
        let step = |text: &str, tip: &str, up: bool| {
            let b = button("chip", Some(text), Some(tip));
            let cmd = cmd.clone();
            b.connect_clicked(move |_| {
                let (min, max, by) = font::SCALE;
                let p = font::current().percent;
                send(&cmd, Cmd::FontScale(if up { (p + by).min(max) } else { p.saturating_sub(by).max(min) }));
            });
            b
        };
        let (less, more) = (step("A−", "Letra más pequeña", false), step("A+", "Letra más grande", true));
        let percent = label("", Some("subtitle"));
        percent.set_width_chars(6);
        percent.set_xalign(0.5);
        line.pack_start(&less, false, false, 0);
        line.pack_start(&percent, false, false, 0);
        line.pack_start(&more, false, false, 0);
        body.pack_start(&line, false, false, 0);

        let line = gtk::Box::new(Orientation::Horizontal, 5);
        line.set_homogeneous(true);
        let weights = font::WEIGHTS
            .iter()
            .map(|&(w, name)| {
                let b = button("chip", Some(name), None);
                let cmd = cmd.clone();
                b.connect_clicked(move |_| send(&cmd, Cmd::FontWeight(w)));
                line.pack_start(&b, true, true, 0);
                b
            })
            .collect();
        body.pack_start(&line, false, false, 0);

        let now = label("", Some("dim small"));
        body.pack_start(&now, false, false, 0);
        let line = gtk::Box::new(Orientation::Horizontal, 8);
        let theme = button("chip", Some("Del tema"), None);
        let entry = gtk::Entry::new();
        entry.set_placeholder_text(Some("Buscar fuente"));
        entry.set_width_chars(12);
        line.pack_start(&theme, false, false, 0);
        line.pack_start(&entry, true, true, 0);
        body.pack_start(&line, false, false, 0);
        let hits = vbox(2);
        body.pack_start(&hits, false, false, 0);
        let (c, e) = (cmd.clone(), entry.clone());
        theme.connect_clicked(move |_| {
            e.set_text("");
            send(&c, Cmd::FontFamily(String::new()));
        });
        let cmd = cmd.clone();
        entry.connect_changed(move |e| {
            hits.foreach(|w| hits.remove(w));
            let text = e.text();
            let all = if text.trim().is_empty() { Vec::new() } else { font::installed() };
            // pocas: cada una se escribe con su letra y hay que cargarla
            let found = font::search(&all, &text, 6);
            if found.is_empty() && !text.trim().is_empty() {
                hits.add(&label("Ninguna fuente instalada se llama así", Some("dim small")));
            }
            for family in found {
                let b = button("row", None, None);
                let lb = label(family, None);
                let attrs = gtk::pango::AttrList::new();
                attrs.insert(gtk::pango::AttrString::new_family(family));
                lb.set_attributes(Some(&attrs));
                b.add(&lb);
                let (cmd, family) = (cmd.clone(), family.to_string());
                b.connect_clicked(move |_| send(&cmd, Cmd::FontFamily(family.clone())));
                hits.add(&b);
            }
            hits.show_all();
        });
        Self { less, more, percent, weights, theme, now }
    }

    fn render(&self) {
        let f = font::current();
        self.percent.set_text(&format!("{} %", f.percent));
        self.less.set_sensitive(f.percent > font::SCALE.0);
        self.more.set_sensitive(f.percent < font::SCALE.1);
        for (b, (w, _)) in self.weights.iter().zip(font::WEIGHTS) {
            set_class(b, "on", w == f.weight);
        }
        set_class(&self.theme, "on", f.family.is_empty());
        self.now.set_text(&if f.family.is_empty() { "Fuente del tema".into() } else { format!("Fuente: {}", f.family) });
    }
}

impl ThemesView {
    fn new(cmd: &OnCmd) -> Self {
        let frame = Frame::new(cmd, "Temas", "more", None);
        let body = vbox(8);
        let dark = Rc::new(Cell::new(false));
        let themes = choices(&body, "TEMA", 4, &THEMES, |k| Some(sample(k, &dark).upcast()), cmd, Cmd::Style);
        let colors = [
            ColorPick::new(&body, "COLOR PRIMARIO", "Barras, botones encendidos y selección", &PRIMARY, cmd, Cmd::Primary),
            ColorPick::new(&body, "COLOR SECUNDARIO", "Fondo de la isla y el panel", &SECONDARY, cmd, Cmd::Secondary),
        ];
        let font = FontPick::new(&body, cmd);
        let sizes = crate::ui::style::SIZES.map(|s| (s.key, s.name));
        let sizes = choices(&body, "TAMAÑO", 3, &sizes, |_| None, cmd, Cmd::Size);
        let bar = |k| {
            let b = Bar::sample(k);
            b.set_value(Some(0.62));
            Some(b.area().clone().upcast())
        };
        let bars = choices(&body, "BARRA DE CARGA", 3, &bars::STYLES, bar, cmd, Cmd::Bar);

        let line = gtk::Box::new(Orientation::Horizontal, 10);
        line.pack_start(&label("Grosor", Some("subtitle")), false, false, 0);
        let (min, max, _) = bars::WIDTH;
        let width = gtk::Scale::with_range(Orientation::Horizontal, min as f64, max as f64, 1.0);
        width.set_value_pos(gtk::PositionType::Right);
        let lock = Rc::new(Cell::new(false));
        let (c, l) = (cmd.clone(), lock.clone());
        width.connect_value_changed(move |w| {
            if !l.get() {
                send(&c, Cmd::BarWidth(w.value().round() as u32));
            }
        });
        line.pack_start(&width, true, true, 0);
        body.pack_start(&line, false, false, 0);

        let hidden = choices(&body, "BURBUJAS CON LA ISLA ESCONDIDA", 5, &crate::ui::tabbub::STYLES, |_| None, cmd, Cmd::TabBubbles);
        frame.add(&scroller(&body, 420));
        Self { frame, groups: [themes, sizes, bars, hidden], colors, font, width, lock, dark }
    }
}

impl View for ThemesView {
    frame!();

    fn render(&self, c: &LiveCtx) {
        let (bar, px) = bars::current();
        let now = [c.style.as_str(), crate::ui::style::size().key, bar, c.tab_bubbles];
        for (group, now) in self.groups.iter().zip(now) {
            for (key, b) in group {
                set_class(b, "on", *key == now);
            }
        }
        self.font.render();
        for (pick, own) in self.colors.iter().zip(skins::current().own) {
            pick.render(own);
        }
        self.lock.set(true);
        self.width.set_value(px as f64);
        self.lock.set(false);
        if self.dark.replace(c.modes.dark) != c.modes.dark {
            self.frame.root.queue_draw();
        }
    }
}

/// Botón cuadrado de acceso: icono y nombre.
pub fn act_button(icon: &str, text: &str, tip: &str, cmd: &OnCmd, c: Cmd) -> gtk::Button {
    let b = button("act", None, Some(tip));
    let inner = vbox(3);
    inner.set_valign(Align::Center);
    inner.pack_start(&icon_image(icon, 18), false, false, 0);
    let lb = plain(text, "time-small");
    lb.set_xalign(0.5);
    inner.pack_start(&lb, false, false, 0);
    b.add(&inner);
    let cmd = cmd.clone();
    b.connect_clicked(move |_| send(&cmd, c.clone()));
    b
}

/// Muestra de un estilo: su muesca sobre un fondo mitad claro y mitad oscuro.
fn sample(key: &'static str, dark: &Rc<Cell<bool>>) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_size_request(62, 36);
    let dark = dark.clone();
    area.connect_draw(move |a, cr| {
        let (w, h) = (a.allocated_width() as f64, a.allocated_height() as f64);
        for (x, shade) in [(0.0, 0.85), (w / 2.0, 0.25)] {
            cr.set_source_rgb(shade, shade, shade);
            cr.rectangle(x, 0.0, w / 2.0, h);
            let _ = cr.fill();
        }
        let skin = skins::with_colors(skin_for(key, dark.get()), skins::current().own);
        let (w, h) = (w - 32.0, 24.0);
        cr.translate(16.0, if skin.floating { 6.0 } else { 0.0 });
        let path = if skin.floating { round_path(w, h, skin.radius[0]) } else { notch_path(Some("top"), w, h) };
        paint_body(cr, &path, &skin, skin.alpha, w, h, Some("top"));
        gtk::glib::Propagation::Stop
    });
    area
}

impl View for MoreView {
    frame!();

    fn render(&self, c: &LiveCtx) {
        let on = |key: &str| c.features.iter().any(|(k, on)| *k == key && *on);
        for (t, b) in &self.tools {
            let v = tool_visible(t, on);
            b.set_visible(v);
            // la celda de la rejilla también, o queda un hueco
            if let Some(cell) = b.parent() {
                cell.set_visible(v);
            }
        }
        for (key, t) in &self.switches {
            t.set(on(key));
        }
    }
}

/// Hora de la cabecera.
pub fn set_clock(v: &dyn View, c: &LiveCtx) {
    v.clock().set_text(&hm(c.now, c.clock24));
}

/// Herramientas: temporizador, Pomodoro, copias, recordatorios, dólar y clima.
pub fn tools(cmd: &OnCmd) -> Vec<(&'static str, Box<dyn View>)> {
    vec![
        ("timer", Box::new(TimerView::new(cmd))),
        ("pomo", Box::new(PomoView::new(cmd))),
        ("clip", Box::new(ClipView::new(cmd))),
        ("reminders", Box::new(RemindersView::new(cmd))),
        ("day", Box::new(DayView::new(cmd))),
        ("clickup", Box::new(ClickupView::new(cmd))),
        ("fx", Box::new(FxView::new(cmd))),
        ("weather", Box::new(WeatherView::new(cmd))),
    ]
}

fn centered(text: &str, cls: &str) -> Label {
    let lb = label(text, Some(cls));
    lb.set_xalign(0.5);
    lb.set_ellipsize(gtk::pango::EllipsizeMode::None);
    lb
}

/// Rejilla de botones «chip» de ancho igual.
fn chips(per_line: u32, items: &[(&str, Cmd)], cmd: &OnCmd) -> gtk::FlowBox {
    let fb = gtk::FlowBox::new();
    fb.set_selection_mode(gtk::SelectionMode::None);
    fb.set_min_children_per_line(per_line);
    fb.set_max_children_per_line(per_line);
    fb.set_homogeneous(true);
    fb.set_column_spacing(6);
    fb.set_row_spacing(6);
    for (text, c) in items {
        fb.add(&cmd_button("chip", text, cmd, c.clone()));
    }
    fb
}

struct TimerView {
    frame: Frame,
    big: Label,
    stop: gtk::Button,
}

impl TimerView {
    fn new(cmd: &OnCmd) -> Self {
        let stop = cmd_button("chip danger", "Detener", cmd, Cmd::Timer(0));
        stop.show_all();
        stop.set_no_show_all(true);
        let frame = Frame::new(cmd, "Temporizador", "home", Some(stop.upcast_ref()));
        let big = centered("—", "huge");
        frame.add(&big);
        let items: Vec<(String, Cmd)> = [1, 3, 5, 10, 15, 25, 30, 45, 60, 90]
            .iter()
            .map(|m| (format!("{m} min"), Cmd::Timer(*m)))
            .collect();
        let items: Vec<(&str, Cmd)> = items.iter().map(|(t, c)| (t.as_str(), c.clone())).collect();
        frame.add(&chips(5, &items, cmd));
        Self { frame, big, stop }
    }
}

impl View for TimerView {
    frame!();

    fn render(&self, c: &LiveCtx) {
        let mut s = TimerState::default();
        s.live(c);
        self.big.set_text(&s.text);
        set_accent(&self.big, s.stop_visible.then_some("orange"));
        self.stop.set_visible(s.stop_visible);
    }
}

struct PomoView {
    frame: Frame,
    phase: Label,
    time: Label,
    cycle: Label,
    play: gtk::Image,
    /// Enfoque, descanso, descanso largo y «largo cada»; y seguir solo.
    spins: [gtk::SpinButton; 4],
    auto: gtk::Switch,
    /// Evita que el repintado mande los mismos ajustes de vuelta.
    filling: Rc<Cell<bool>>,
}

impl PomoView {
    fn new(cmd: &OnCmd) -> Self {
        let reset = cmd_button("chip", "Reiniciar", cmd, Cmd::Pomo("reset"));
        let frame = Frame::new(cmd, "Pomodoro", "home", Some(reset.upcast_ref()));
        let (phase, time, cycle) = (centered("", "subtitle"), centered("", "huge"), centered("", "dim"));
        for w in [&phase, &time, &cycle] {
            frame.add(w);
        }
        let ctr = gtk::Box::new(Orientation::Horizontal, 16);
        ctr.set_halign(Align::Center);
        let play = icon_image("media-playback-start-symbolic", 24);
        let b = button("ctrl", None, Some("Iniciar / pausar"));
        b.add(&play);
        let c = cmd.clone();
        b.connect_clicked(move |_| send(&c, Cmd::Pomo("toggle")));
        ctr.pack_start(&b, false, false, 0);
        let skip = icon_button("media-skip-forward-symbolic", "Saltar a la siguiente fase", cmd, Cmd::Pomo("skip"));
        ctr.pack_start(&skip, false, false, 0);
        frame.add(&ctr);
        frame.add(&label("AJUSTES", Some("section")));
        let grid = gtk::Grid::new();
        grid.set_row_spacing(6);
        grid.set_column_spacing(10);
        let spec = [("Enfoque (min)", 180.0), ("Descanso (min)", 60.0), ("Descanso largo (min)", 120.0), ("Descanso largo cada (sesiones)", 12.0)];
        let spins = spec.map(|(_, max)| gtk::SpinButton::with_range(1.0, max, 1.0));
        for (i, ((text, _), sp)) in spec.iter().zip(&spins).enumerate() {
            let l = label(text, None);
            l.set_xalign(0.0);
            l.set_hexpand(true);
            grid.attach(&l, 0, i as i32, 1, 1);
            grid.attach(sp, 1, i as i32, 1, 1);
        }
        let auto = gtk::Switch::new();
        auto.set_halign(Align::End);
        let l = label("Pasar solo a la siguiente fase", None);
        l.set_xalign(0.0);
        grid.attach(&l, 0, 4, 1, 1);
        grid.attach(&auto, 1, 4, 1, 1);
        frame.add(&grid);
        let filling = Rc::new(Cell::new(false));
        let push = {
            let (cmd, spins, auto, filling) = (cmd.clone(), spins.clone(), auto.clone(), filling.clone());
            Rc::new(move || {
                if !filling.get() {
                    let v = |i: usize| spins[i].value_as_int().max(1) as u32;
                    send(&cmd, Cmd::PomoConf(v(0), v(1), v(2), v(3), auto.is_active()));
                }
            })
        };
        for sp in &spins {
            let p = push.clone();
            sp.connect_value_changed(move |_| p());
        }
        let p = push.clone();
        auto.connect_active_notify(move |_| p());
        Self { frame, phase, time, cycle, play, spins, auto, filling }
    }
}

impl View for PomoView {
    frame!();

    fn render(&self, c: &LiveCtx) {
        let mut s = PomoState::default();
        s.live(c);
        self.phase.set_text(&s.phase);
        set_accent(&self.phase, Some(&s.accent));
        self.time.set_text(&s.time);
        set_accent(&self.time, c.pomo.active.then_some(s.accent.as_str()));
        self.cycle.set_text(&s.cycle);
        let icon = if c.pomo.running { "media-playback-pause-symbolic" } else { "media-playback-start-symbolic" };
        self.play.set_from_icon_name(Some(icon), gtk::IconSize::LargeToolbar);
        let (w, s, l, e, a) = c.pomo.conf;
        self.filling.set(true);
        for (sp, v) in self.spins.iter().zip([w, s, l, e]) {
            // no pisar lo que el usuario está escribiendo
            if !sp.has_focus() && sp.value_as_int() != v as i32 {
                sp.set_value(v as f64);
            }
        }
        if self.auto.is_active() != a {
            self.auto.set_active(a);
        }
        self.filling.set(false);
    }
}

struct ClipView {
    frame: Frame,
    cmd: OnCmd,
    list: List<(Vec<String>, Vec<crate::services::devclip::Out>)>,
}

impl ClipView {
    fn new(cmd: &OnCmd) -> Self {
        let clear = cmd_button("chip danger", "Borrar todo", cmd, Cmd::ClipClear);
        let frame = Frame::new(cmd, "Portapapeles", "home", Some(clear.upcast_ref()));
        let list = List::new(2);
        frame.add(&scroller(&list.area, 280));
        Self { frame, cmd: cmd.clone(), list }
    }
}

impl View for ClipView {
    frame!();

    fn render(&self, c: &LiveCtx) {
        self.list.fill((c.clipboard.clone(), c.clip_dev.clone()), |(items, dev), add| {
            if !dev.is_empty() {
                add(label("DEV · LO ÚLTIMO COPIADO", Some("section")).upcast_ref());
            }
            for o in dev {
                let one: String = o.value.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect();
                let (cmd, text) = (self.cmd.clone(), o.value.clone());
                let click = Box::new(move || send(&cmd, Cmd::Copy(text.clone()))) as Box<dyn Fn()>;
                let r = row("applications-development-symbolic", &o.title, &one, Some("blue"), Some(click), None);
                r.set_tooltip_text(Some("Pulsa para copiar el resultado"));
                add(r.upcast_ref());
            }
            if !dev.is_empty() && !items.is_empty() {
                add(label("HISTORIAL", Some("section")).upcast_ref());
            }
            for t in items {
                let one: String = t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect();
                let lines = t.lines().count().max(1);
                let n = t.chars().count();
                let sub = if lines > 1 { format!("{lines} líneas · {n} caracteres") } else { format!("{n} caracteres") };
                let rm = icon_button("window-close-symbolic", "Quitar", &self.cmd, Cmd::ClipDel(t.clone()));
                let (cmd, text) = (self.cmd.clone(), t.clone());
                let click = Box::new(move || send(&cmd, Cmd::Copy(text.clone()))) as Box<dyn Fn()>;
                add(row("edit-paste-symbolic", &one, &sub, None, Some(click), Some(rm.upcast_ref())).upcast_ref());
            }
            if items.is_empty() {
                add(&empty("Copia algo y aparecerá aquí"));
            }
        });
    }
}

/// «Mañana» de los recordatorios: mañana a las 9:00, hora local.
fn tomorrow_9() -> Option<f64> {
    let d = gtk::glib::DateTime::now_local().ok()?.add_days(1).ok()?;
    let at = gtk::glib::DateTime::from_local(d.year(), d.month(), d.day_of_month(), 9, 0, 0.0).ok()?;
    Some(at.to_unix() as f64)
}

struct RemindersView {
    frame: Frame,
    cmd: OnCmd,
    entry: gtk::Entry,
    hint: Label,
    list: List<(Vec<(String, String, String, bool)>, Vec<(String, f64)>)>,
    state: Rc<RefCell<RemindersState>>,
    /// Último aviso de «listo» o «falta texto»: gana a la pista hasta que se escriba.
    note: Rc<RefCell<Option<(String, &'static str)>>>,
}

impl RemindersView {
    fn new(cmd: &OnCmd) -> Self {
        let frame = Frame::new(cmd, "Recordatorios", "home", None);
        let entry = gtk::Entry::new();
        entry.set_placeholder_text(Some("¿Qué te recuerdo? «llamar a Ana en 20 min»"));
        frame.add(&entry);
        let hint = label("", Some("dim small"));
        frame.add(&hint);
        let state: Rc<RefCell<RemindersState>> = Rc::default();
        let note: Rc<RefCell<Option<(String, &'static str)>>> = Rc::default();
        let quick: [(&str, Option<f64>); 6] = [
            ("5 min", Some(5.0)),
            ("15 min", Some(15.0)),
            ("30 min", Some(30.0)),
            ("1 h", Some(60.0)),
            ("2 h", Some(120.0)),
            ("Mañana", None),
        ];
        let add = {
            let (cmd, e, n) = (cmd.clone(), entry.clone(), note.clone());
            Rc::new(move |mins: Option<Option<f64>>| {
                let text = e.text().trim().to_string();
                if text.is_empty() {
                    *n.borrow_mut() = Some(("Primero escribe qué te recuerdo".into(), "orange"));
                    e.grab_focus();
                    return;
                }
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
                let at = match mins {
                    None => None,
                    Some(Some(m)) => Some(now + m * 60.0),
                    Some(None) => tomorrow_9(),
                };
                e.set_text("");
                *n.borrow_mut() = Some((format!("Listo: «{text}»"), "green"));
                send(&cmd, Cmd::ReminderAdd(text, at));
            })
        };
        let a = add.clone();
        entry.connect_activate(move |_| a(None));
        let (n, st) = (note.clone(), state.clone());
        entry.connect_changed(move |e| {
            if !e.text().is_empty() {
                n.borrow_mut().take();
            }
            st.borrow_mut().set_entry(e.text().trim());
        });
        let fb = gtk::FlowBox::new();
        fb.set_selection_mode(gtk::SelectionMode::None);
        fb.set_min_children_per_line(3); // salta de línea antes que salirse del panel
        fb.set_max_children_per_line(6);
        fb.set_homogeneous(true);
        fb.set_column_spacing(6);
        fb.set_row_spacing(6);
        for (text, mins) in quick {
            let b = button("chip", Some(text), None);
            let a = add.clone();
            b.connect_clicked(move |_| a(Some(mins)));
            fb.add(&b);
        }
        frame.add(&fb);
        let list = List::new(2);
        frame.add(&scroller(&list.area, 300));
        Self { frame, cmd: cmd.clone(), entry, hint, list, state, note }
    }
}

impl View for RemindersView {
    frame!();

    fn enter(&self) {
        let e = self.entry.clone();
        gtk::glib::idle_add_local_once(move || e.grab_focus());
    }

    fn render(&self, c: &LiveCtx) {
        let mut s = self.state.borrow_mut();
        s.live(c);
        match self.note.borrow().as_ref() {
            Some((text, accent)) => {
                self.hint.set_text(text);
                set_accent(&self.hint, Some(accent));
            }
            None => {
                self.hint.set_text(&s.hint);
                let parsed = s.hint.starts_with("Te aviso");
                set_accent(&self.hint, parsed.then_some("blue"));
            }
        }
        let rows: Vec<_> = c
            .reminders
            .iter()
            .zip(&s.rows)
            .map(|(r, v)| (r.id.clone(), v.text.clone(), v.sub.clone(), v.soon))
            .collect();
        let header = s.header.clone();
        let now = c.now;
        self.list.fill((rows, c.reminders_fired.clone()), |(rows, fired), add| {
            if !fired.is_empty() {
                add(label("YA SONARON · POSPONER", Some("section")).upcast_ref());
            }
            for (text, at) in fired {
                let line = gtk::Box::new(Orientation::Horizontal, 4);
                for (t, m) in [("5 min", 5), ("15 min", 15), ("1 h", 60), ("Mañana", 24 * 60)] {
                    line.pack_start(&cmd_button("chip", t, &self.cmd, Cmd::ReminderSnooze(text.clone(), m)), false, false, 0);
                }
                let done = icon_button("emblem-ok-symbolic", "Hecho", &self.cmd, Cmd::ReminderSnooze(text.clone(), 0));
                add(row("alarm-symbolic", text, &format!("sonó {}", ago_long(*at, now)), Some("orange"), None, Some(done.upcast_ref())).upcast_ref());
                add(line.upcast_ref());
            }
            if !rows.is_empty() {
                add(label(&header, Some("section")).upcast_ref());
            }
            for (id, text, sub, soon) in rows {
                let del = icon_button("edit-delete-symbolic", "Borrar", &self.cmd, Cmd::ReminderDel(id.clone()));
                let accent = soon.then_some("orange");
                add(row("alarm-symbolic", text, sub, accent, None, Some(del.upcast_ref())).upcast_ref());
            }
            if rows.is_empty() {
                add(&empty("No tienes recordatorios"));
            }
        });
    }

    fn leave(&self) {
        self.note.borrow_mut().take();
    }
}

/// Lista que se lee de otro servicio: título, cuándo se leyó, botón, error y filas.
struct Synced<T> {
    area: gtk::Box,
    note: Label,
    sync: gtk::Button,
    error: Label,
    list: List<(Vec<T>, &'static str)>,
}

impl<T: Clone + PartialEq + 'static> Synced<T> {
    fn new(title: &str, tip: &str, cmd: &OnCmd, sync: Cmd) -> Self {
        let area = vbox(2);
        area.set_margin_top(8);
        let head = gtk::Box::new(Orientation::Horizontal, 8);
        head.pack_start(&label(title, Some("section")), true, true, 0);
        let sync = icon_button("view-refresh-symbolic", tip, cmd, sync);
        head.pack_end(&sync, false, false, 0);
        let note = plain("", "dim small");
        head.pack_end(&note, false, false, 0);
        area.pack_start(&head, false, false, 0);
        let error = plain("", "orange small");
        error.set_line_wrap(true);
        error.set_xalign(0.0);
        area.pack_start(&error, false, false, 0);
        let list = List::new(2);
        area.pack_start(&list.area, false, false, 0);
        on_demand(&[area.upcast_ref(), error.upcast_ref(), sync.upcast_ref()]);
        Self { area, note, sync, error, list }
    }

    fn fill(&self, rows: Vec<T>, note: &str, error: Option<&str>, none: &'static str, make: impl Fn(&T) -> Widget) {
        self.note.set_text(note);
        self.error.set_text(error.unwrap_or_default());
        self.error.set_visible(error.is_some());
        self.list.fill((rows, none), |(rows, none), add| {
            rows.iter().for_each(|t| add(&make(t)));
            if rows.is_empty() && !none.is_empty() {
                add(&empty(none));
            }
        });
    }
}

/// Piezas que se muestran según los datos, no con el `show_all` del panel.
fn on_demand(ws: &[&Widget]) {
    for w in ws {
        w.show_all();
        w.set_no_show_all(true);
        w.hide();
    }
}

/// Desplaza la lista lo justo para que se vea entero algo que se acaba de mostrar.
fn reveal(w: &gtk::Box) {
    let w = w.clone();
    // su sitio se sabe cuando GTK lo ha colocado
    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
        let port = w.ancestor(gtk::Viewport::static_type()).and_then(|v| v.downcast::<gtk::Viewport>().ok());
        let Some((adj, body)) = port.and_then(|v| Some((v.vadjustment()?, v.child()?))) else { return };
        if let Some((_, y)) = w.translate_coordinates(&body, 0, 0) {
            adj.clamp_page(f64::from(y), f64::from(y + w.allocated_height()));
        }
    });
}

/// Filas de «Mi día» que al pulsarlas enseñan sus demás acciones; solo una abierta a la vez.
#[derive(Clone, Default)]
struct Unfold {
    open: Rc<RefCell<Option<String>>>,
    rows: Rc<RefCell<Vec<(String, gtk::glib::WeakRef<gtk::Box>)>>>,
}

impl Unfold {
    fn toggle(&self, key: &str) {
        let same = self.open.borrow().as_deref() == Some(key);
        *self.open.borrow_mut() = (!same).then(|| key.to_string());
        self.rows.borrow_mut().retain(|(k, w)| match w.upgrade() {
            Some(w) => {
                w.set_visible(!same && k == key);
                if w.is_visible() {
                    reveal(&w);
                }
                true
            }
            None => false,
        });
    }

    /// `make` recibe la fila ya con su clic, si hay más acciones; van debajo.
    fn wrap(&self, key: &str, more: &[gtk::Button], make: impl FnOnce(Option<Box<dyn Fn()>>) -> gtk::Box) -> Widget {
        if more.is_empty() {
            return make(None).upcast();
        }
        let (me, k) = (self.clone(), key.to_string());
        let area = vbox(0);
        area.pack_start(&make(Some(Box::new(move || me.toggle(&k)))), false, false, 0);
        let acts = gtk::Box::new(Orientation::Horizontal, 6);
        acts.set_margin_start(42);
        acts.set_margin_bottom(6);
        more.iter().for_each(|b| acts.pack_start(b, false, false, 0));
        on_demand(&[acts.upcast_ref()]);
        acts.set_visible(self.open.borrow().as_deref() == Some(key));
        area.pack_start(&acts, false, false, 0);
        self.rows.borrow_mut().retain(|(_, w)| w.upgrade().is_some());
        self.rows.borrow_mut().push((key.into(), acts.downgrade()));
        area.upcast()
    }
}

/// «Mi día»: qué haces ahora, qué viene después y qué está hecho, con el total y el resumen para copiar.
struct DayView {
    frame: Frame,
    cmd: OnCmd,
    entry: gtk::Entry,
    total: gtk::Button,
    hours: Label,
    parts: Label,
    now: gtk::Box,
    now_list: List<(Vec<DayItem>, bool)>,
    /// El detalle de la tarea actual, que cambia cada segundo.
    live: RefCell<Option<Label>>,
    later: Synced<DayItem>,
    done: gtk::Box,
    done_list: List<Vec<DayItem>>,
    nothing: Widget,
    unfold: Unfold,
    /// Qué hará Intro, o la pregunta antes de borrar: siempre una línea, para que la lista no se mueva entre los dos clics.
    hint: Label,
    confirm: Confirm,
}

impl DayView {
    fn new(cmd: &OnCmd) -> Self {
        use crate::services::daytasks::parse_meeting;
        let copy = cmd_button("chip", "Copiar resumen", cmd, Cmd::DayCopy);
        copy.set_tooltip_text(Some("Horas, tareas, reuniones, commits y PR de hoy, para el daily"));
        let frame = Frame::new(cmd, "Mi día", "home", Some(copy.upcast_ref()));
        let hours = label("", Some("subtitle"));
        let total = button("row", None, Some("Ver tareas y reuniones por separado"));
        total.add(&hours);
        let parts = plain("", "dim small");
        parts.set_xalign(0.0);
        parts.set_margin_start(8);
        on_demand(&[total.upcast_ref(), parts.upcast_ref()]);
        let p = parts.clone();
        total.connect_clicked(move |_| p.set_visible(!p.is_visible()));
        frame.add(&total);
        frame.add(&parts);
        let entry = gtk::Entry::new();
        entry.set_placeholder_text(Some("¿En qué trabajas?"));
        // con el foco puesto GTK esconde el texto de ejemplo: esta línea sigue a la vista
        let hint = plain(&day_hint(""), "dim small");
        hint.set_ellipsize(gtk::pango::EllipsizeMode::End);
        hint.set_xalign(0.0);
        hint.set_margin_start(8);
        let h = hint.clone();
        entry.connect_changed(move |e| h.set_text(&day_hint(&e.text())));
        let c = cmd.clone();
        entry.connect_activate(move |e| {
            let text = e.text().trim().to_string();
            if !text.is_empty() {
                e.set_text("");
                send(&c, if parse_meeting(&text).is_some() { Cmd::MeetLog(text) } else { Cmd::DayStart(text) });
            }
        });
        frame.add(&entry);
        frame.add(&hint);
        let group = |title: &str, list: &gtk::Box| {
            let b = vbox(2);
            b.set_margin_top(8);
            b.pack_start(&label(title, Some("section")), false, false, 0);
            b.pack_start(list, false, false, 0);
            on_demand(&[b.upcast_ref()]);
            b
        };
        let (now_list, done_list) = (List::new(2), List::new(2));
        let (now, done) = (group("AHORA", &now_list.area), group("HECHO", &done_list.area));
        let later = Synced::new("DESPUÉS", "Sincronizar calendario", cmd, Cmd::MeetingsSync);
        let nothing = empty("Aún no tienes nada hoy");
        on_demand(&[&nothing]);
        let body = vbox(0);
        for w in [now.upcast_ref::<Widget>(), later.area.upcast_ref(), done.upcast_ref(), &nothing] {
            body.pack_start(w, false, false, 0);
        }
        frame.add(&scroller(&body, 400));
        let (live, unfold) = (RefCell::default(), Unfold::default());
        Self { frame, cmd: cmd.clone(), entry, total, hours, parts, now, now_list, live, later, done, done_list, nothing, unfold, hint, confirm: Confirm::default() }
    }

    /// Papelera: el primer clic pregunta en la línea de ayuda y el segundo borra.
    fn trash(&self, id: &str, text: &str) -> gtk::Button {
        let ask = format!("Pulsa otra vez para borrar «{text}»");
        let v = (&self.cmd, &self.confirm, &self.hint);
        let b = confirm_button("user-trash-symbolic", "Borrar (pide confirmación)", id.into(), ask, v, Cmd::DayDel(id.into()));
        let hint = self.hint.clone();
        b.connect_clicked(move |_| set_accent(&hint, Some("orange")));
        b
    }

    /// `running`: si el reloj de la tarea actual está en marcha.
    fn item(&self, item: &DayItem, running: bool) -> Widget {
        let chip = |text: &str, cmd: Cmd| cmd_button("chip", text, &self.cmd, cmd);
        match item {
            DayItem::Task(t) => {
                let ctl = gtk::Box::new(Orientation::Horizontal, 2);
                let put = |icon: &str, tip: &str, cmd: Cmd| ctl.pack_start(&icon_button(icon, tip, &self.cmd, cmd), false, false, 0);
                let mut more = Vec::new();
                if t.current && running {
                    put("media-playback-pause-symbolic", "Pausar", Cmd::DayToggle);
                } else if !t.done {
                    put("media-playback-start-symbolic", "Seguir con esta", Cmd::DayResume(t.id.clone()));
                } else {
                    more.push(chip("Seguir", Cmd::DayResume(t.id.clone())));
                }
                if t.current {
                    put("emblem-ok-symbolic", "Terminar", Cmd::DayDone);
                }
                more.extend(t.url.iter().map(|u| chip("Abrir", Cmd::OpenWeb(u.clone()))));
                ctl.pack_start(&self.trash(&t.id, &t.text), false, false, 0);
                let accent = t.current.then_some(if running { "green" } else { "orange" });
                let sub = task_sub(t, running);
                self.unfold.wrap(&t.id, &more, |f| row("document-edit-symbolic", &t.text, &sub, accent, f, Some(ctl.upcast_ref())))
            }
            DayItem::Logged(m) => {
                let more = [
                    chip("− 5 min", Cmd::MeetAdjust(m.id.clone(), -5)),
                    chip("+ 5 min", Cmd::MeetAdjust(m.id.clone(), 5)),
                ];
                let dur = crate::services::daytasks::fmt_dur(m.secs);
                self.unfold.wrap(&m.id, &more, |f| row("x-office-calendar-symbolic", &m.text, &dur, None, f, Some(self.trash(&m.id, &m.text).upcast_ref())))
            }
            DayItem::Event(m) => {
                let go = match (&m.log, &m.url) {
                    (Some(id), _) => Some(chip("Registrar", Cmd::MeetLogEvent(id.clone()))),
                    (_, Some(u)) => Some(chip("Entrar", Cmd::MeetJoin(u.clone()))),
                    _ => None,
                };
                row("x-office-calendar-symbolic", &m.title, &m.sub, m.accent, None, go.as_ref().map(|b| b.upcast_ref())).upcast()
            }
            DayItem::Clickup(n, failed) => {
                let sub = match (failed, n) {
                    (true, _) => "no se pudo leer".into(),
                    (_, 1) => "1 tarea".into(),
                    (_, n) => format!("{n} tareas"),
                };
                let cmd = self.cmd.clone();
                let go = Box::new(move || send(&cmd, Cmd::Go("clickup"))) as Box<dyn Fn()>;
                let next = icon_image("go-next-symbolic", 16);
                row("view-list-symbolic", "Elegir de ClickUp", &sub, failed.then_some("orange"), Some(go), Some(next.upcast_ref())).upcast()
            }
        }
    }
}

/// Qué hará Intro con lo escrito.
fn day_hint(text: &str) -> String {
    use crate::services::daytasks::{fmt_dur, parse_meeting};
    match parse_meeting(text) {
        _ if text.trim().is_empty() => "Con duración, «Diseño 45 min», registra una reunión".into(),
        Some((_, secs)) => format!("Intro registra una reunión de {}", fmt_dur(secs)),
        None => "Intro empieza la tarea".into(),
    }
}

/// «en marcha · 45:00 hoy · proyecto»; las que no son la actual, solo el tiempo y el sitio.
fn task_sub(t: &DayRow, running: bool) -> String {
    let time = if t.current {
        format!("{} · {} hoy", if running { "en marcha" } else { "en pausa" }, crate::fmt::fmt_secs(t.secs))
    } else if t.secs > 0.0 {
        format!("{} hoy", crate::services::daytasks::fmt_dur(t.secs))
    } else {
        (if t.done { "hecha" } else { "pendiente" }).into()
    };
    if t.place.is_empty() { time } else { format!("{time} · {}", t.place) }
}

impl View for DayView {
    frame!();

    fn enter(&self) {
        let e = self.entry.clone();
        gtk::glib::idle_add_local_once(move || e.grab_focus());
    }

    fn leave(&self) {
        self.confirm.clear();
    }

    fn waiting(&self) -> bool {
        self.confirm.pending(6).is_some()
    }

    fn render(&self, c: &LiveCtx) {
        if !self.waiting() {
            self.hint.set_text(&day_hint(&self.entry.text()));
            set_accent(&self.hint, None);
        }
        let d = &c.day;
        let hours = crate::services::daytasks::total_text(d.total);
        self.total.set_visible(hours.is_some());
        match hours {
            Some((total, parts)) => {
                self.hours.set_text(&format!("{total} hoy"));
                self.parts.set_text(&parts.join(" · "));
            }
            None => self.parts.hide(),
        }
        let [mut now, later, done] = d.groups();
        self.now.set_visible(!now.is_empty());
        self.done.set_visible(!done.is_empty());
        self.later.area.set_visible(!later.is_empty() || d.meetings.is_some());
        self.nothing.set_visible(now.is_empty() && later.is_empty() && done.is_empty() && d.meetings.is_none());
        // el tiempo cambia cada segundo: se actualiza en su sitio y la lista solo se rehace si cambia lo demás
        for i in &mut now {
            if let DayItem::Task(t) = i {
                t.secs = 0.0;
            }
        }
        self.now_list.fill((now, d.running), |(rows, running), add| {
            for i in rows {
                let w = self.item(i, *running);
                *self.live.borrow_mut() = find_dim(&w);
                add(&w);
            }
        });
        if let (Some(l), Some(t)) = (self.live.borrow().as_ref(), d.rows.iter().find(|t| t.current)) {
            let sub = task_sub(t, d.running);
            if l.text() != sub {
                l.set_text(&sub);
            }
        }
        self.later.sync.set_visible(d.meetings.is_some());
        let (note, error, none) = d.meetings.as_ref().map_or(("", None, ""), |k| (k.note.as_str(), k.error.as_deref(), k.empty));
        self.later.fill(later, note, error, none, |i| self.item(i, false));
        self.done_list.fill(done, |rows, add| rows.iter().for_each(|i| add(&self.item(i, false))));
    }
}

/// Tus tareas de ClickUp, para empezar una.
struct ClickupView {
    frame: Frame,
    cmd: OnCmd,
    tasks: Synced<ClickRow>,
}

impl ClickupView {
    fn new(cmd: &OnCmd) -> Self {
        let frame = Frame::new(cmd, "ClickUp", "day", None);
        let tasks = Synced::new("TAREAS ABIERTAS", "Sincronizar ClickUp", cmd, Cmd::ClickupSync);
        tasks.sync.show();
        frame.add(&scroller(&tasks.area, 400));
        Self { frame, cmd: cmd.clone(), tasks }
    }
}

impl View for ClickupView {
    frame!();

    fn render(&self, c: &LiveCtx) {
        self.tasks.area.set_visible(c.day.clickup.is_some());
        let Some(k) = &c.day.clickup else { return };
        self.tasks.fill(k.rows.clone(), &k.note, k.error.as_deref(), k.empty, |t| {
            let go = icon_button("media-playback-start-symbolic", "Empezar", &self.cmd, Cmd::ClickupStart(t.id.clone()));
            let open = t.url.clone().map(|u| {
                let cmd = self.cmd.clone();
                Box::new(move || send(&cmd, Cmd::OpenWeb(u.clone()))) as Box<dyn Fn()>
            });
            row("view-list-symbolic", &t.name, &t.sub, t.accent, open, Some(go.upcast_ref())).upcast()
        });
    }
}

struct FxView {
    frame: Frame,
    big: Label,
    change: Label,
    day: Label,
    range: Label,
    spark: Spark,
    usd: gtk::Entry,
    cop: gtk::Entry,
    source: Label,
    trm: Rc<Cell<Option<f64>>>,
}

impl FxView {
    fn new(cmd: &OnCmd) -> Self {
        let refresh = icon_button("view-refresh-symbolic", "Actualizar", cmd, Cmd::FxRefresh);
        let frame = Frame::new(cmd, "Dólar hoy", "home", Some(refresh.upcast_ref()));
        let top = gtk::Box::new(Orientation::Horizontal, 10);
        let big = label("—", Some("huge"));
        top.pack_start(&big, false, false, 0);
        let side = vbox(0);
        side.set_valign(Align::Center);
        let (change, day) = (label("", Some("subtitle")), label("", Some("dim small")));
        side.pack_start(&change, false, false, 0);
        side.pack_start(&day, false, false, 0);
        top.pack_start(&side, true, true, 0);
        frame.add(&top);
        let tile = vbox(4);
        tile.style_context().add_class("wtile");
        let head = gtk::Box::new(Orientation::Horizontal, 0);
        head.pack_start(&label("Últimos 30 días", Some("dim small")), true, true, 0);
        let range = label("", Some("dim small"));
        head.pack_end(&range, false, false, 0);
        tile.pack_start(&head, false, false, 0);
        let spark = Spark::new(GREEN, 0.0, 1.0, 48);
        tile.pack_start(&spark.area, false, false, 0);
        frame.add(&tile);
        frame.add(&label("CONVERTIR", Some("section")));
        let grid = gtk::Grid::new();
        grid.set_column_spacing(8);
        grid.set_row_spacing(6);
        let (usd, cop) = (gtk::Entry::new(), gtk::Entry::new());
        usd.set_placeholder_text(Some("1"));
        for (i, (name, e)) in [("USD", &usd), ("COP", &cop)].into_iter().enumerate() {
            e.set_hexpand(true);
            e.set_input_purpose(gtk::InputPurpose::Number);
            grid.attach(&label(name, Some("subtitle")), 0, i as i32, 1, 1);
            grid.attach(e, 1, i as i32, 1, 1);
        }
        frame.add(&grid);
        let source = label("", Some("dim small"));
        frame.add(&source);
        let trm: Rc<Cell<Option<f64>>> = Rc::default();
        let lock = Rc::new(Cell::new(false));
        for (src, dst, from_usd) in [(&usd, &cop, true), (&cop, &usd, false)] {
            let (dst, trm, lock) = (dst.clone(), trm.clone(), lock.clone());
            src.connect_changed(move |e| {
                let Some(v) = trm.get() else { return };
                if lock.replace(true) {
                    return;
                }
                dst.set_text(&fx_convert(&e.text(), v, from_usd));
                lock.set(false);
            });
        }
        Self { frame, big, change, day, range, spark, usd, cop, source, trm }
    }
}

impl View for FxView {
    frame!();

    fn render(&self, c: &LiveCtx) {
        let mut s = FxState::default();
        s.live(c);
        self.big.set_text(&s.big);
        self.change.set_text(&s.change);
        let up = c.fx.trm.zip(c.fx.prev).map(|(t, p)| t.total_cmp(&p));
        set_accent(&self.change, match up {
            Some(std::cmp::Ordering::Greater) => Some("red"),
            Some(std::cmp::Ordering::Less) => Some("green"),
            _ => None,
        });
        self.day.set_text(&s.day);
        self.range.set_text(&s.range);
        let vals: Vec<f64> = c.fx.history.iter().map(|(_, v)| *v).collect();
        if let (Some(lo), Some(hi)) = (vals.iter().copied().reduce(f64::min), vals.iter().copied().reduce(f64::max)) {
            let pad = ((hi - lo) * 0.15).max(1.0);
            self.spark.set_values(vals, Some(lo - pad), Some(hi + pad));
        }
        self.cop.set_placeholder_text(Some(&s.cop_placeholder));
        self.source.set_text(&s.source);
        if self.trm.replace(c.fx.trm) != c.fx.trm && c.fx.trm.is_some() {
            let t = self.usd.text();
            self.usd.set_text("");
            self.usd.set_text(&t); // recalcula con la TRM nueva
        }
    }
}

const TILE_NAMES: [(&str, &str); 8] = [
    ("feels", "Sensación"),
    ("humidity", "Humedad"),
    ("wind", "Viento"),
    ("clouds", "Nubes"),
    ("rain", "Lluvia hoy"),
    ("uv", "Índice UV"),
    ("sunrise", "Amanecer"),
    ("sunset", "Atardecer"),
];

struct WeatherView {
    frame: Frame,
    icon: crate::ui::draw::WeatherIcon,
    temp: Label,
    desc: Label,
    place: Label,
    range: Label,
    tiles: Vec<(&'static str, Label)>,
    hours: List<Vec<(String, String, String, String)>>,
    days: List<Vec<(String, String, String, String, String, (f64, f64))>>,
    entry: gtk::Entry,
    status: Label,
}

impl WeatherView {
    fn new(cmd: &OnCmd) -> Self {
        let refresh = icon_button("view-refresh-symbolic", "Actualizar", cmd, Cmd::WeatherRefresh);
        let frame = Frame::new(cmd, "Clima", "home", Some(refresh.upcast_ref()));
        let body = vbox(10);
        let now = gtk::Box::new(Orientation::Horizontal, 14);
        let icon = crate::ui::draw::WeatherIcon::new(64, true);
        now.pack_start(&icon.area, false, false, 0);
        let temp = label("—", Some("huge"));
        temp.set_ellipsize(gtk::pango::EllipsizeMode::None);
        now.pack_start(&temp, false, false, 0);
        let info = vbox(2);
        info.set_valign(Align::Center);
        let (desc, place, range) = (label("", Some("subtitle")), label("", Some("dim")), label("", Some("dim")));
        for w in [&desc, &place, &range] {
            info.pack_start(w, false, false, 0);
        }
        now.pack_start(&info, true, true, 0);
        body.pack_start(&now, false, false, 0);
        let grid = gtk::Grid::new();
        grid.set_column_spacing(6);
        grid.set_row_spacing(6);
        grid.set_column_homogeneous(true);
        let tiles = TILE_NAMES
            .iter()
            .enumerate()
            .map(|(n, (key, title))| {
                let t = vbox(1);
                t.style_context().add_class("wtile");
                t.pack_start(&label(title, Some("dim small")), false, false, 0);
                let v = label("—", Some("wtile-v"));
                t.pack_start(&v, false, false, 0);
                grid.attach(&t, n as i32 % 4, n as i32 / 4, 1, 1);
                (*key, v)
            })
            .collect();
        body.pack_start(&grid, false, false, 0);
        body.pack_start(&label("PRÓXIMAS 24 HORAS", Some("section")), false, false, 0);
        let hours = List::new(0);
        hours.area.set_orientation(Orientation::Horizontal);
        hours.area.set_spacing(2);
        let hsw = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
        hsw.set_policy(PolicyType::Automatic, PolicyType::Never);
        hsw.set_propagate_natural_height(true);
        hsw.add(&hours.area);
        body.pack_start(&hsw, false, false, 0);
        body.pack_start(&label("PRÓXIMOS 7 DÍAS", Some("section")), false, false, 0);
        let days = List::new(2);
        body.pack_start(&days.area, false, false, 0);
        let line = gtk::Box::new(Orientation::Horizontal, 8);
        line.set_margin_top(4);
        let entry = gtk::Entry::new();
        entry.set_placeholder_text(Some("Ciudad (p. ej. Medellín)"));
        line.pack_start(&icon_image("find-location-symbolic", 16), false, false, 0);
        line.pack_start(&entry, true, true, 0);
        let change = button("chip", Some("Cambiar"), None);
        line.pack_start(&change, false, false, 0);
        body.pack_start(&line, false, false, 0);
        let set_city = {
            let c = cmd.clone();
            move |e: &gtk::Entry| {
                let text = e.text().trim().to_string();
                e.set_text("");
                if !text.is_empty() {
                    send(&c, Cmd::City(text));
                }
            }
        };
        let s = set_city.clone();
        entry.connect_activate(move |e| s(e));
        let e = entry.clone();
        change.connect_clicked(move |_| set_city(&e));
        let status = label("", Some("dim small"));
        body.pack_start(&status, false, false, 0);
        frame.add(&scroller(&body, 470));
        Self { frame, icon, temp, desc, place, range, tiles, hours, days, entry, status }
    }
}

impl View for WeatherView {
    frame!();

    fn leave(&self) {
        self.entry.set_text("");
    }

    fn render(&self, c: &LiveCtx) {
        let mut s = WeatherState::default();
        s.live(c);
        self.status.set_text(&s.status);
        set_accent(&self.status, (c.weather.error.is_some() && !c.weather.loading).then_some("red"));
        self.place.set_text(&s.place);
        let Some(d) = &c.weather.data else { return };
        self.icon.set_kind(&d.kind);
        self.temp.set_text(&s.temp);
        self.desc.set_text(&s.desc);
        self.range.set_text(&s.range);
        for (key, value) in &s.tiles {
            if let Some((_, lb)) = self.tiles.iter().find(|(k, _)| k == key) {
                lb.set_text(value);
                lb.set_tooltip_text(Some(&if *key == "wind" { wind_tooltip(d) } else { value.clone() }));
            }
        }
        let hours: Vec<_> = d
            .hours
            .iter()
            .zip(&s.hours)
            .map(|(h, (lb, t, pop))| (lb.clone(), h.kind.clone(), t.clone(), pop.clone()))
            .collect();
        self.hours.fill(hours, |hours, add| {
            for (lb, kind, t, pop) in hours {
                let col = vbox(3);
                col.set_size_request(44, -1);
                col.pack_start(&centered(lb, "hour"), false, false, 0);
                let ic = crate::ui::draw::WeatherIcon::new(24, false);
                ic.set_kind(kind);
                col.pack_start(&ic.area, false, false, 0);
                col.pack_start(&centered(t, "subtitle"), false, false, 0);
                col.pack_start(&centered(pop, "pop"), false, false, 0);
                add(col.upcast_ref());
            }
        });
        let days: Vec<_> = d
            .days
            .iter()
            .zip(&s.days)
            .map(|(x, (n, lo, hi, pop))| (n.clone(), x.kind.clone(), pop.clone(), lo.clone(), hi.clone(), (x.min, x.max)))
            .collect();
        self.days.fill(days, |days, add| {
            // la barra de cada día se mide contra el rango de toda la semana
            let gmin = days.iter().map(|d| d.5 .0).fold(f64::INFINITY, f64::min);
            let gmax = days.iter().map(|d| d.5 .1).fold(f64::NEG_INFINITY, f64::max);
            for (name, kind, pop, lo, hi, (tmin, tmax)) in days {
                let line = gtk::Box::new(Orientation::Horizontal, 10);
                let n = label(name, Some("subtitle"));
                n.set_size_request(62, -1);
                line.pack_start(&n, false, false, 0);
                let ic = crate::ui::draw::WeatherIcon::new(22, false);
                ic.set_kind(kind);
                line.pack_start(&ic.area, false, false, 0);
                let p = label(pop.trim(), Some("pop"));
                p.set_size_request(34, -1);
                line.pack_start(&p, false, false, 0);
                line.pack_end(&label(hi, Some("subtitle")), false, false, 0);
                line.pack_end(&temp_bar(*tmin, *tmax, gmin, gmax), false, false, 0);
                line.pack_end(&label(lo, Some("dim")), false, false, 0);
                add(line.upcast_ref());
            }
        });
    }
}

/// Tramo (inicio, fin) entre 0 y 1 de la temperatura del día dentro del rango de la semana.
pub fn bar_span(lo: f64, hi: f64, gmin: f64, gmax: f64) -> (f64, f64) {
    let r = (gmax - gmin).max(1.0);
    let a = ((lo - gmin) / r).clamp(0.0, 1.0);
    let b = ((hi - gmin) / r).clamp(a + 0.04, 1.0);
    (a.min(0.96), b)
}

/// Barra de mínima a máxima del día, de azul (frío) a naranja (calor).
fn temp_bar(lo: f64, hi: f64, gmin: f64, gmax: f64) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_size_request(90, 6);
    area.set_valign(Align::Center);
    area.set_tooltip_text(Some(&format!("{lo:.0}° a {hi:.0}°")));
    let (a, b) = bar_span(lo, hi, gmin, gmax);
    area.connect_draw(move |w, cr| {
        let (ww, hh) = (w.allocated_width() as f64, w.allocated_height() as f64);
        let r = hh / 2.0;
        let pill = |x0: f64, x1: f64| {
            cr.new_sub_path();
            cr.arc(x0 + r, r, r, std::f64::consts::FRAC_PI_2, 3.0 * std::f64::consts::FRAC_PI_2);
            cr.arc(x1 - r, r, r, -std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
            cr.close_path();
        };
        pill(0.0, ww);
        cr.set_source_rgba(0.5, 0.5, 0.55, 0.25);
        let _ = cr.fill();
        let g = gtk::cairo::LinearGradient::new(0.0, 0.0, ww, 0.0);
        g.add_color_stop_rgb(0.0, 0.35, 0.62, 1.0);
        g.add_color_stop_rgb(1.0, 1.0, 0.55, 0.2);
        pill(a * ww, (b * ww).max(a * ww + hh));
        let _ = cr.set_source(&g);
        let _ = cr.fill();
        gtk::glib::Propagation::Stop
    });
    area
}

/// Desarrollo: agentes y lista de tareas en curso.
pub fn dev(cmd: &OnCmd) -> Vec<(&'static str, Box<dyn View>)> {
    vec![("agents", Box::new(AgentsView::new(cmd))), ("tasks", Box::new(TasksView::new(cmd)))]
}

use crate::services::agents::{self as ag, AgentsData};

/// Lo que se enseña de un agente.
#[derive(PartialEq)]
struct AgentBlock {
    icon: &'static str,
    name: &'static str,
    running: bool,
    limits: Vec<(String, Option<String>, Option<f64>)>,
    note: Option<String>,
    tokens: Vec<String>,
}

struct AgentsView {
    frame: Frame,
    cmd: OnCmd,
    list: List<(Vec<AgentBlock>, bool)>,
    foot: Label,
}

const AGENTS_HELP: [(&str, &str); 4] = [
    ("Tokens", "Son los trozos de texto que lee y escribe el agente; una palabra suele ocupar uno o dos. «Enviado» es lo nuevo que recibe, «respuesta» lo que escribe y «caché» la conversación que se vuelve a leer en cada turno. Por eso la caché es casi siempre la cifra más alta."),
    ("Límite", "Es el porcentaje de tu plan que ya usaste, según el propio servicio. Al llegar al 100 % toca esperar al reinicio."),
    ("Por qué no coinciden", "Los tokens se cuentan solo en este equipo. El límite suma todo lo que usas con tu cuenta, y cada modelo y tipo de token pesa distinto."),
    ("De dónde sale", "Los tokens se leen cada 5 min de los archivos que cada agente guarda aquí. El límite se pide al servicio cada 5 min con un agente en marcha y cada 30 si no. ↻ actualiza todo al momento."),
];

impl AgentsView {
    fn new(cmd: &OnCmd) -> Self {
        let refresh = icon_button("view-refresh-symbolic", "Refrescar consumo", cmd, Cmd::AgentsRefresh);
        let frame = Frame::new(cmd, "Agentes", "home", Some(refresh.upcast_ref()));
        let body = vbox(12);
        body.set_margin_end(12); // sitio para la barra de desplazamiento
        let list = List::new(14);
        body.pack_start(&list.area, false, false, 0);
        let help = vbox(6);
        help.set_margin_top(6);
        for (title, text) in AGENTS_HELP {
            help.pack_start(&plain(title, "small"), false, false, 0);
            info(&help, text);
        }
        let how = gtk::Expander::new(None);
        how.set_label_widget(Some(&plain("¿Cómo funciona?", "small")));
        how.add(&help);
        body.pack_start(&how, false, false, 0);
        frame.add(&scroller(&body, 420));
        let foot = label("", Some("dim small"));
        frame.add(&foot);
        Self { frame, cmd: cmd.clone(), list, foot }
    }
}

const AG_TOOLS: [(&str, &str); 3] = [("claude", "Claude Code"), ("codex", "Codex"), ("opencode", "OpenCode")];

fn no_quota(key: &str) -> &'static str {
    match key {
        "claude" => "inicia sesión con «claude» en una terminal",
        "codex" => "inicia sesión con «codex»",
        _ => "su proveedor no informa la cuota (solo OpenRouter)",
    }
}

fn usage_of<'a>(d: &'a AgentsData, key: &str) -> Option<&'a ag::Usage> {
    match key {
        "claude" => d.claude.as_ref(),
        "codex" => d.codex.as_ref(),
        "opencode" => d.opencode.as_ref(),
        _ => None,
    }
}

impl View for AgentsView {
    frame!();

    fn enter(&self) {
        send(&self.cmd, Cmd::AgentsSeen);
    }

    fn render(&self, c: &LiveCtx) {
        let d = &c.agents;
        let mut blocks: Vec<_> = AG_TOOLS
            .iter()
            .filter_map(|&(key, name)| {
                let (lims, usage) = (d.limits(key), usage_of(d, key).filter(|u| u.month > 0));
                let running = c.agents_running.contains(&key);
                if lims.is_empty() && usage.is_none() && !running {
                    return None;
                }
                let stale = d.claude_as_of.filter(|t| key == "claude" && !lims.is_empty() && c.now - t > 3600.0);
                let note = match stale {
                    Some(t) => Some(format!("Límite leído {}: abre Claude Code para renovarlo", ag::ago_text(t, c.now))),
                    None => lims.is_empty().then(|| format!("Límite sin dato: {}", no_quota(key))),
                };
                let tokens = usage.map_or(Vec::new(), |u| {
                    let [day, week, month] = [u.tokens, u.week, u.month].map(ag::fmt_tokens);
                    vec![
                        format!("Hoy {day} · 7 días {week} · 30 días {month}"),
                        if u.tokens > 0 { format!("De hoy: {}", ag::usage_sub(u)) } else { "Sin uso hoy".into() },
                    ]
                });
                let limits = lims.iter().map(|l| ag::quota_lines(l, c.now, c.clock24)).collect();
                Some(AgentBlock { icon: ag::name_of(key).1, name, running, limits, note, tokens })
            })
            .collect();
        // los que solo se detectan (Cursor, Gemini, VS Code)
        for key in c.agents_running.iter().filter(|k| AG_TOOLS.iter().all(|(t, _)| t != *k)) {
            let (name, icon) = ag::name_of(key);
            let note = Some("Solo se detecta: no publica su consumo".into());
            blocks.push(AgentBlock { icon, name, running: true, limits: Vec::new(), note, tokens: Vec::new() });
        }
        self.list.fill((blocks, d.updated.is_some()), |(blocks, read), add| {
            for a in blocks {
                let b = vbox(4);
                let pair = |left: &Label, right: &str, accent: Option<&str>| {
                    let line = gtk::Box::new(Orientation::Horizontal, 8);
                    line.pack_start(left, true, true, 0);
                    let r = plain(right, "small");
                    set_accent(&r, accent);
                    line.pack_end(&r, false, false, 0);
                    line
                };
                let head = gtk::Box::new(Orientation::Horizontal, 8);
                head.pack_start(&icon_image(a.icon, 20), false, false, 0);
                let state = if a.running { ("en marcha", Some("green")) } else { ("cerrado", None) };
                head.pack_start(&pair(&label(a.name, Some("subtitle")), state.0, state.1), true, true, 0);
                b.pack_start(&head, false, false, 0);
                for (name, sub, used) in &a.limits {
                    let hot = used.is_some_and(|u| u >= ag::WARN_AT);
                    let right = used.map_or("sin dato".into(), |u| format!("usado {u:.0} %"));
                    b.pack_start(&pair(&plain(name, "small"), &right, hot.then_some("orange")), false, false, 0);
                    if let Some(u) = used {
                        let bar = Bar::new(false);
                        bar.set_value(Some(u / 100.0));
                        bar.set_hot(hot);
                        b.pack_start(bar.area(), false, false, 0);
                    }
                    if let Some(s) = sub {
                        info(&b, s);
                    }
                }
                if let Some(n) = &a.note {
                    info(&b, n);
                }
                if let Some((total, split)) = a.tokens.split_first() {
                    let t = plain("Tokens en este equipo", "small");
                    t.set_xalign(0.0);
                    b.pack_start(&t, false, false, 0);
                    info(&b, total);
                    split.iter().for_each(|x| info(&b, x));
                }
                add(b.upcast_ref());
            }
            if blocks.is_empty() {
                add(&empty(if *read { "Sin consumo de Claude, Codex ni OpenCode" } else { "Leyendo…" }));
            }
        });
        self.foot.set_text(&d.updated.map_or(String::new(), |t| format!("Actualizado a las {}", hm(t, c.clock24))));
    }
}

/// Tareas en curso: todas las actividades, también las que no caben en burbujas.
struct TasksView {
    frame: Frame,
    cmd: OnCmd,
    list: List<Vec<(String, String, String, String)>>,
    subs: RefCell<Vec<Label>>,
}

impl TasksView {
    fn new(cmd: &OnCmd) -> Self {
        let frame = Frame::new(cmd, "Tareas en curso", "home", None);
        let list = List::new(2);
        frame.add(&scroller(&list.area, 360));
        Self { frame, cmd: cmd.clone(), list, subs: RefCell::default() }
    }
}

impl View for TasksView {
    frame!();

    fn render(&self, c: &LiveCtx) {
        let rows = task_rows(&c.tasks);
        // la lista solo se rehace si cambia qué hay en curso; el detalle se actualiza en su sitio
        let keys: Vec<_> = rows.iter().map(|r| (r.key.clone(), r.icon.clone(), r.title.clone(), r.page.clone())).collect();
        let subs = &self.subs;
        self.list.fill(keys, |keys, add| {
            subs.borrow_mut().clear();
            for (_, icon, title, page) in keys {
                let cmd = self.cmd.clone();
                // `Cmd::Go` lleva un nombre fijo: las páginas a las que llevan las actividades
                const PAGES: [&str; 13] = [
                    "home", "agents", "pomo", "reminders", "downloads", "timer", "bt", "record", "github",
                    "presence", "weather", "tasks", "day",
                ];
                let go = PAGES.iter().copied().find(|p| p == page).unwrap_or("home");
                let click = Box::new(move || send(&cmd, Cmd::Go(go))) as Box<dyn Fn()>;
                let r = row(icon, title, "", None, Some(click), None);
                if let Some(l) = find_dim(r.upcast_ref()) {
                    subs.borrow_mut().push(l);
                }
                add(r.upcast_ref());
            }
            if keys.is_empty() {
                add(&empty("No hay tareas en curso"));
            }
        });
        for (l, r) in self.subs.borrow().iter().zip(&rows) {
            if l.text() != r.sub {
                l.set_text(&r.sub);
            }
        }
    }
}

/// Subtítulo de una fila de `row`: su etiqueta «dim».
fn find_dim(w: &Widget) -> Option<Label> {
    if let Some(l) = w.downcast_ref::<Label>() {
        return l.style_context().has_class("dim").then(|| l.clone());
    }
    w.downcast_ref::<gtk::Container>()?.children().iter().find_map(find_dim)
}

/// Servidores locales y proyectos git.
pub fn dev2(cmd: &OnCmd) -> Vec<(&'static str, Box<dyn View>)> {
    vec![
        ("servers", Box::new(ServersView::new(cmd))),
        ("projects", Box::new(ProjectsView::new(cmd))),
        ("repo", Box::new(RepoView::new(cmd))),
        ("pr", Box::new(PrView::new(cmd))),
    ]
}

/// Detalle de una PR: descripción, checks, revisiones y acciones (aprobar, pedir cambios, fusionar, cerrar).
struct PrView {
    frame: Frame,
    cmd: OnCmd,
    list: List<(Option<crate::dev::github::PrDetail>, bool, bool)>,
    msg: Label,
    changes: gtk::Entry,
    ask: gtk::Box,
    confirm: Confirm,
    cur: Rc<RefCell<Option<(String, u64)>>>,
}

impl PrView {
    fn new(cmd: &OnCmd) -> Self {
        let frame = Frame::new(cmd, "Pull request", "projects", None);
        let list = List::new(2);
        frame.add(&scroller(&list.area, 380));
        let line = gtk::Box::new(Orientation::Horizontal, 6);
        let changes = gtk::Entry::new();
        changes.set_placeholder_text(Some("Qué cambios pides…"));
        line.pack_start(&changes, true, true, 0);
        let go = button("chip", Some("Pedir cambios"), Some("Enviar una revisión que pide cambios con este texto"));
        line.pack_start(&go, false, false, 0);
        line.show_all();
        line.set_no_show_all(true); // manda `render`, no el `show_all` del panel
        frame.add(&line);
        let msg = label("", Some("dim small"));
        msg.set_line_wrap(true);
        frame.add(&msg);
        let cur: Rc<RefCell<Option<(String, u64)>>> = Rc::default();
        let run = {
            let (cmd, cur, e) = (cmd.clone(), cur.clone(), changes.clone());
            move || {
                let t = e.text().trim().to_string();
                if let (Some((r, n)), false) = (cur.borrow().clone(), t.is_empty()) {
                    send(&cmd, Cmd::PrChanges(r, n, t));
                    e.set_text("");
                }
            }
        };
        let r = run.clone();
        changes.connect_activate(move |_| r());
        go.connect_clicked(move |_| run());
        Self { frame, cmd: cmd.clone(), list, msg, changes, ask: line, confirm: Confirm::default(), cur }
    }
}

impl View for PrView {
    frame!();

    fn leave(&self) {
        self.confirm.clear();
        self.changes.set_text("");
    }

    fn waiting(&self) -> bool {
        self.confirm.pending(6).is_some()
    }

    fn render(&self, c: &LiveCtx) {
        let g = &c.dev.gh;
        *self.cur.borrow_mut() = g.pr.as_ref().map(|d| (d.repo.clone(), d.num));
        if self.confirm.pending(6).is_none() {
            match &g.msg {
                Some((t, a)) => {
                    self.msg.set_text(t);
                    set_accent(&self.msg, Some(a));
                }
                None => self.msg.set_text(""),
            }
        }
        let busy = g.pr.as_ref().is_some_and(|d| g.busy.contains(&d.url));
        // GitHub no deja revisar una PR propia
        let own = g.pr.as_ref().zip(g.login.as_ref()).is_some_and(|(d, me)| d.author.eq_ignore_ascii_case(me));
        self.ask.set_visible(!own);
        self.changes.set_sensitive(g.pr.as_ref().is_some_and(|d| d.state == "OPEN"));
        let (v, cmd) = ((&self.cmd, &self.confirm, &self.msg), &self.cmd);
        self.list.fill((g.pr.clone(), busy, own), |(d, busy, own), add| {
            let Some(d) = d else {
                add(working("Leyendo la PR de GitHub…").upcast_ref());
                return;
            };
            let state = match (d.state.as_str(), d.draft) {
                ("MERGED", _) => ("fusionada", Some("green")),
                ("CLOSED", _) => ("cerrada", Some("red")),
                (_, true) => ("borrador", None),
                _ => match d.review.as_str() {
                    "APPROVED" => ("aprobada", Some("green")),
                    "CHANGES_REQUESTED" => ("piden cambios", Some("orange")),
                    _ => ("abierta, sin aprobar", Some("blue")),
                },
            };
            let sub = format!("{}#{} · {} · {}", d.repo, d.num, d.author, state.0);
            add(row("emblem-shared-symbolic", &d.title, &sub, state.1, None, None).upcast_ref());
            let flow = label(&format!("{}  →  {}   ·   +{} −{} en {} archivos", d.head, d.base, d.additions, d.deletions, d.files), Some("dim"));
            flow.set_xalign(0.0);
            flow.set_tooltip_text(Some("Rama origen → rama destino"));
            add(flow.upcast_ref());
            let line = big_line();
            line.pack_start(&big("web-browser-symbolic", "GitHub", None, v, Cmd::OpenWeb(d.url.clone())), false, false, 0);
            if d.state == "OPEN" && !busy {
                if !own {
                    line.pack_start(&big("emblem-ok-symbolic", "Aprobar", Some((format!("approve:{}", d.url), "Aprobar la PR".into())), v, Cmd::PrAction(d.repo.clone(), d.num, "approve")), false, false, 0);
                }
                if d.review == "APPROVED" && !d.draft {
                    line.pack_start(&big("object-merge-symbolic", "Fusionar", Some((format!("merge:{}", d.url), "Fusionar la PR".into())), v, Cmd::PrAction(d.repo.clone(), d.num, "merge")), false, false, 0);
                }
                line.pack_start(&big("window-close-symbolic", "Cerrar", Some((format!("close:{}", d.url), "Cerrar la PR sin fusionar".into())), v, Cmd::PrAction(d.repo.clone(), d.num, "close")), false, false, 0);
            } else if *busy {
                line.pack_start(&working("Enviando a GitHub…"), false, false, 0);
            }
            add(line.upcast_ref());
            let body: String = d.body.trim().chars().take(1500).collect();
            let text = label(if body.is_empty() { "Sin descripción" } else { &body }, Some("small"));
            text.set_line_wrap(true);
            text.set_xalign(0.0);
            text.set_selectable(true);
            add(text.upcast_ref());
            if !d.checks.is_empty() {
                let bx = vbox(4);
                for (name, st) in &d.checks {
                    let (icon, accent) = match st.as_str() {
                        "SUCCESS" | "NEUTRAL" | "SKIPPED" => ("emblem-ok-symbolic", Some("green")),
                        "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED" => ("dialog-error-symbolic", Some("red")),
                        _ => ("emblem-synchronizing-symbolic", Some("orange")),
                    };
                    bx.pack_start(&row(icon, name, &st.to_lowercase(), accent, None, None), false, false, 0);
                }
                let bad = d.checks.iter().filter(|(_, s)| matches!(s.as_str(), "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT")).count();
                let title = label(&format!("CHECKS · {}{}", d.checks.len(), if bad > 0 { format!(" · {bad} fallan") } else { String::new() }), Some("section"));
                add(fold(title.upcast_ref(), bx.upcast_ref(), "checks", bad > 0, &Rc::default()).upcast_ref());
            }
            if !d.reviews.is_empty() {
                add(label(&format!("REVISIONES · {}", d.reviews.len()), Some("section")).upcast_ref());
                for (who, st) in &d.reviews {
                    let (t, accent) = match st.as_str() {
                        "APPROVED" => ("aprobó", Some("green")),
                        "CHANGES_REQUESTED" => ("pidió cambios", Some("orange")),
                        "COMMENTED" => ("comentó", None),
                        _ => ("revisó", None),
                    };
                    add(row("avatar-default-symbolic", who, t, accent, None, None).upcast_ref());
                }
            }
            let _ = cmd;
        });
    }
}

type RepoData = (Option<crate::dev::repo::RepoDetail>, Option<&'static str>, Vec<crate::dev::github::Pr>, Vec<crate::dev::ci::Item>);

/// Motor de proyectos: un repo como en GitHub Desktop (cambios, commit, ramas, historial, push/pull y PR).
struct RepoView {
    frame: Frame,
    cmd: OnCmd,
    list: List<RepoData>,
    msg: Label,
    commit: gtk::Entry,
    branch: gtk::Entry,
    confirm: Confirm,
    open: Rc<RefCell<HashMap<String, bool>>>,
    path: Rc<RefCell<String>>,
    /// Rama destino elegida para la PR (vacía: la principal del repo).
    target: Rc<RefCell<String>>,
}

impl RepoView {
    fn new(cmd: &OnCmd) -> Self {
        let path: Rc<RefCell<String>> = Rc::default();
        let refresh = {
            let (cmd, path) = (cmd.clone(), path.clone());
            ctrl("view-refresh-symbolic", "Traer novedades del remoto (git fetch)", move || send(&cmd, Cmd::GitFetch(path.borrow().clone())))
        };
        let frame = Frame::new(cmd, "Proyecto", "projects", Some(refresh.upcast_ref()));
        let list = List::new(2);
        frame.add(&scroller(&list.area, 360));
        let line = gtk::Box::new(Orientation::Horizontal, 6);
        let commit = gtk::Entry::new();
        commit.set_placeholder_text(Some("Mensaje del commit"));
        line.pack_start(&commit, true, true, 0);
        let go = button("chip", Some("Commit"), Some("Hacer commit con lo que está en el stage"));
        line.pack_start(&go, false, false, 0);
        frame.add(&line);
        let line = gtk::Box::new(Orientation::Horizontal, 6);
        let branch = gtk::Entry::new();
        branch.set_placeholder_text(Some("Rama nueva, p. ej. arreglo-login"));
        line.pack_start(&branch, true, true, 0);
        let mk = button("chip", Some("Crear rama"), Some("Crear la rama y cambiarse a ella (git switch -c)"));
        line.pack_start(&mk, false, false, 0);
        frame.add(&line);
        let msg = label("", Some("dim small"));
        msg.set_line_wrap(true);
        frame.add(&msg);
        let submit = |e: &gtk::Entry, b: &gtk::Button, f: fn(String, String) -> Cmd| {
            let run = {
                let (cmd, path, e) = (cmd.clone(), path.clone(), e.clone());
                move || {
                    let t = e.text().trim().to_string();
                    if !t.is_empty() {
                        send(&cmd, f(path.borrow().clone(), t));
                        e.set_text("");
                    }
                }
            };
            let r = run.clone();
            e.connect_activate(move |_| r());
            b.connect_clicked(move |_| run());
        };
        submit(&commit, &go, Cmd::GitCommit);
        submit(&branch, &mk, Cmd::GitNewBranch);
        Self { frame, cmd: cmd.clone(), list, msg, commit, branch, confirm: Confirm::default(), open: Rc::default(), path, target: Rc::default() }
    }
}

impl View for RepoView {
    frame!();

    fn leave(&self) {
        self.confirm.clear();
        self.commit.set_text("");
        self.branch.set_text("");
    }

    fn waiting(&self) -> bool {
        self.confirm.pending(6).is_some()
    }

    fn render(&self, c: &LiveCtx) {
        let dv = &c.dev;
        let det = dv.detail.clone();
        if let Some(d) = &det {
            if *self.path.borrow() != d.path {
                self.target.borrow_mut().clear();
            }
            *self.path.borrow_mut() = d.path.clone();
        }
        if self.confirm.pending(6).is_none() {
            match &dv.git_msg {
                Some((t, a)) => {
                    self.msg.set_text(t);
                    set_accent(&self.msg, Some(a));
                }
                None => self.msg.set_text(""),
            }
        }
        let busy = det.as_ref().and_then(|d| dv.syncing.iter().find(|(p, _)| *p == d.path).map(|(_, op)| *op));
        let slug = det.as_ref().and_then(|d| d.slug.clone());
        let prs: Vec<_> = dv.gh.mine.iter().chain(dv.gh.theirs.iter()).filter(|p| Some(&p.repo) == slug.as_ref()).cloned().collect();
        let ci: Vec<_> = dv.ci.iter().filter(|it| Some(&it.slug) == slug.as_ref()).cloned().collect();
        let (v, open, now, cmd, target) = ((&self.cmd, &self.confirm, &self.msg), &self.open, c.now, &self.cmd, &self.target);
        self.list.fill((det, busy, prs, ci), |(det, busy, prs, ci), add| {
            let Some(d) = det else {
                add(working("Leyendo el repo…").upcast_ref());
                return;
            };
            let p = d.path.clone();
            // cabecera: qué es, dónde estás y qué falta por subir o bajar
            let mut sub: Vec<String> = d.kind.iter().cloned().collect();
            sub.push(format!("rama {}", d.branch));
            match &d.upstream {
                None => sub.push("sin publicar".into()),
                Some(_) if d.ahead + d.behind == 0 => sub.push("al día con el remoto".into()),
                Some(_) => {
                    if d.ahead > 0 {
                        sub.push(format!("↑{} por subir", d.ahead));
                    }
                    if d.behind > 0 {
                        sub.push(format!("↓{} por bajar", d.behind));
                    }
                }
            }
            if let Some(op) = busy {
                sub.push(match *op { "pull" => "bajando…", "push" => "subiendo…", _ => "trabajando…" }.into());
            }
            let accent = if d.behind > 0 { Some("blue") } else if d.ahead > 0 || d.upstream.is_none() { Some("orange") } else { Some("green") };
            let head = row("folder-symbolic", &d.name, &sub.join(" · "), accent, None, None);
            head.set_tooltip_text(Some(&crate::dev::gitwatch::short(&d.path)));
            add(head.upcast_ref());
            let line = big_line();
            if let Some(op) = busy {
                let what = match *op { "pull" => "Bajando…", "push" => "Subiendo…", "commit" => "Haciendo commit…", "switch" => "Cambiando de rama…", "merge" => "Fusionando…", "stash" => "Stash…", _ => "Trabajando…" };
                line.pack_start(&working(what), false, false, 0);
            } else {
                if d.behind > 0 {
                    line.pack_start(&big("go-down-symbolic", "Pull", None, v, Cmd::GitSync(p.clone(), "pull")), false, false, 0);
                }
                if d.upstream.is_none() {
                    line.pack_start(&big("go-up-symbolic", "Publicar", None, v, Cmd::GitSync(p.clone(), "push")), false, false, 0);
                } else if d.ahead > 0 {
                    line.pack_start(&big("go-up-symbolic", "Push", None, v, Cmd::GitSync(p.clone(), "push")), false, false, 0);
                }
            }
            line.pack_start(&big("accessories-text-editor-symbolic", "Editor", None, v, Cmd::OpenEditor(p.clone())), false, false, 0);
            line.pack_start(&big("folder-open-symbolic", "Carpeta", None, v, Cmd::OpenFolder(p.clone())), false, false, 0);
            add(line.upcast_ref());

            if d.merging {
                let extra = gtk::Box::new(Orientation::Horizontal, 2);
                extra.pack_start(&cmd_button("chip danger", "Cancelar merge", cmd, Cmd::GitMerge(p.clone(), "--abort".into())), false, false, 0);
                add(row("dialog-warning-symbolic", "Merge a medias", "Resuelve los conflictos (en rojo), añádelos al stage y haz commit", Some("red"), None, Some(extra.upcast_ref())).upcast_ref());
            }

            // cambios: stage, quitar y descartar
            let body = vbox(4);
            let staged = d.files.iter().filter(|f| f.staged()).count();
            for f in &d.files {
                let extra = gtk::Box::new(Orientation::Horizontal, 2);
                if f.unstaged() || f.conflict() {
                    extra.pack_start(&icon_button("list-add-symbolic", "Añadir al stage", cmd, Cmd::GitStage(p.clone(), vec![f.path.clone()])), false, false, 0);
                }
                if f.staged() {
                    extra.pack_start(&icon_button("list-remove-symbolic", "Quitar del stage", cmd, Cmd::GitUnstage(p.clone(), vec![f.path.clone()])), false, false, 0);
                }
                if f.discardable() {
                    let ask = format!("Vuelve a pulsar ↶ para descartar los cambios de {} (no se pueden recuperar)", f.path);
                    extra.pack_start(&confirm_button("edit-undo-symbolic", "Descartar cambios (pide confirmación)", format!("discard:{}", f.path), ask, v, Cmd::GitDiscard(p.clone(), f.path.clone())), false, false, 0);
                }
                let accent = if f.conflict() { Some("red") } else if f.staged() { Some("green") } else { Some("orange") };
                let name = f.path.rsplit('/').next().unwrap_or(&f.path);
                let dir = f.path.rsplit_once('/').map(|(d, _)| format!(" · {d}/")).unwrap_or_default();
                body.pack_start(&row("text-x-generic-symbolic", name, &format!("{}{dir}", f.label()), accent, None, Some(extra.upcast_ref())), false, false, 0);
            }
            if d.files.is_empty() {
                body.pack_start(&empty("Sin cambios: todo está en commits"), false, false, 0);
            } else {
                let all = gtk::Box::new(Orientation::Horizontal, 6);
                all.pack_start(&cmd_button("chip", "Añadir todo", cmd, Cmd::GitStage(p.clone(), Vec::new())), false, false, 0);
                if staged > 0 {
                    all.pack_start(&cmd_button("chip", "Quitar todo del stage", cmd, Cmd::GitUnstage(p.clone(), Vec::new())), false, false, 0);
                }
                body.pack_start(&all, false, false, 0);
            }
            let title = label(&format!("CAMBIOS · {} · {staged} en stage", d.files.len()), Some("section"));
            add(fold(title.upcast_ref(), body.upcast_ref(), "changes", true, open).upcast_ref());

            // ramas: pulsar una para cambiarse
            let body = vbox(4);
            for b in &d.branches {
                let mut sub = Vec::new();
                match &b.upstream {
                    _ if b.gone => sub.push("su rama remota se borró".to_string()),
                    Some(u) => sub.push(u.clone()),
                    None => sub.push("solo aquí".into()),
                }
                if b.ahead > 0 {
                    sub.push(format!("↑{}", b.ahead));
                }
                if b.behind > 0 {
                    sub.push(format!("↓{}", b.behind));
                }
                let click = (!b.current).then(|| {
                    let (c2, p2, n) = (cmd.clone(), p.clone(), b.name.clone());
                    Box::new(move || send(&c2, Cmd::GitSwitch(p2.clone(), n.clone()))) as Box<dyn Fn()>
                });
                let (icon, accent) = if b.current { ("emblem-default-symbolic", Some("green")) } else { ("media-playlist-shuffle-symbolic", None) };
                let merge = (!b.current).then(|| {
                    let ask = format!("Vuelve a pulsar para fusionar {} en {}", b.name, d.branch);
                    confirm_button("object-merge-symbolic", &format!("Fusionar {} en {} (pide confirmación)", b.name, d.branch), format!("merge:{}", b.name), ask, v, Cmd::GitMerge(p.clone(), b.name.clone()))
                });
                let w = row(icon, &b.name, &sub.join(" · "), accent, click, merge.as_ref().map(|m| m.upcast_ref()));
                w.set_tooltip_text(Some(if b.current { "Rama actual" } else { "Pulsa para cambiarte a esta rama" }));
                body.pack_start(&w, false, false, 0);
            }
            for r in &d.remote_only {
                let (c2, p2, n) = (cmd.clone(), p.clone(), r.clone());
                let click = Box::new(move || send(&c2, Cmd::GitTrack(p2.clone(), n.clone()))) as Box<dyn Fn()>;
                let w = row("network-server-symbolic", r, "solo en el remoto · pulsa para traerla y cambiarte", Some("blue"), Some(click), None);
                body.pack_start(&w, false, false, 0);
            }
            let title = label(&format!("RAMAS · {}{}", d.branches.len(), if d.remote_only.is_empty() { String::new() } else { format!(" · {} remotas", d.remote_only.len()) }), Some("section"));
            add(fold(title.upcast_ref(), body.upcast_ref(), "branches", false, open).upcast_ref());

            // stash: guardar cambios a un lado y recuperarlos
            if !d.stashes.is_empty() || !d.files.is_empty() {
                let body = vbox(4);
                if !d.files.is_empty() {
                    let line = gtk::Box::new(Orientation::Horizontal, 6);
                    line.pack_start(&cmd_button("chip", "Guardar cambios en el stash", cmd, Cmd::GitStash(p.clone(), "push", String::new())), false, false, 0);
                    body.pack_start(&line, false, false, 0);
                }
                for (r, m) in &d.stashes {
                    let extra = gtk::Box::new(Orientation::Horizontal, 2);
                    extra.pack_start(&icon_button("document-revert-symbolic", "Aplicar y quitar del stash (pop)", cmd, Cmd::GitStash(p.clone(), "pop", r.clone())), false, false, 0);
                    let ask = format!("Vuelve a pulsar para borrar {r} (no se puede recuperar)");
                    extra.pack_start(&confirm_button("edit-delete-symbolic", "Borrar (pide confirmación)", format!("drop:{r}"), ask, v, Cmd::GitStash(p.clone(), "drop", r.clone())), false, false, 0);
                    body.pack_start(&row("folder-download-symbolic", m, r, None, None, Some(extra.upcast_ref())), false, false, 0);
                }
                let title = label(&format!("STASH · {}", d.stashes.len()), Some("section"));
                add(fold(title.upcast_ref(), body.upcast_ref(), "stash", false, open).upcast_ref());
            }

            // historial
            let body = vbox(4);
            for l in &d.log {
                let mut sub = vec![l.sha.clone(), l.author.clone()];
                if let Some(t) = l.ts {
                    sub.push(ago_long(t as f64, now));
                }
                if l.unpushed {
                    sub.push("por subir".into());
                }
                body.pack_start(&row("emblem-documents-symbolic", &l.subject, &sub.join(" · "), l.unpushed.then_some("orange"), None, None), false, false, 0);
            }
            if d.log.is_empty() {
                body.pack_start(&empty("Aún no hay commits"), false, false, 0);
            }
            let up = d.log.iter().filter(|l| l.unpushed).count();
            let title = label(&format!("HISTORIAL{}", if up > 0 { format!(" · {up} por subir") } else { String::new() }), Some("section"));
            add(fold(title.upcast_ref(), body.upcast_ref(), "log", false, open).upcast_ref());

            // PR: de qué rama salen los cambios y a cuál entran
            if d.slug.is_some() {
                let body = vbox(6);
                let mut dests: Vec<String> = d.branches.iter().filter(|b| !b.current).map(|b| b.name.clone()).collect();
                if d.branch != d.base && !dests.contains(&d.base) {
                    dests.insert(0, d.base.clone());
                }
                if !dests.contains(&target.borrow()) {
                    *target.borrow_mut() = if dests.contains(&d.base) { d.base.clone() } else { dests.first().cloned().unwrap_or_default() };
                }
                let flow = gtk::Box::new(Orientation::Horizontal, 8);
                let side = |what: &str, w: &Widget| {
                    let b = vbox(2);
                    b.pack_start(&plain(what, "time-small"), false, false, 0);
                    b.pack_start(w, false, false, 0);
                    b
                };
                let from = label(&d.branch, Some("chip"));
                from.set_tooltip_text(Some("Rama origen: la tuya, la que tiene los cambios"));
                flow.pack_start(&side("ORIGEN", from.upcast_ref()), false, false, 0);
                let arrow = icon_image("go-next-symbolic", 18);
                arrow.set_valign(Align::End);
                flow.pack_start(&arrow, false, false, 0);
                let to = gtk::ComboBoxText::new();
                for b in &dests {
                    to.append(Some(b), b);
                }
                to.set_active_id(Some(&target.borrow()));
                to.set_tooltip_text(Some("Rama destino: donde entrarán los cambios al fusionar"));
                flow.pack_start(&side("DESTINO", to.upcast_ref()), true, true, 0);
                body.pack_start(&flow, false, false, 0);
                let state = label("", Some("small"));
                state.set_xalign(0.0);
                state.set_line_wrap(true);
                body.pack_start(&state, false, false, 0);
                let line = big_line();
                body.pack_start(&line, false, false, 0);
                let title = label("", Some("section"));
                // estado y botón según el destino elegido, sin esperar a otro repintado
                let show = {
                    let (d, state, line, v, p, title) = (d.clone(), state.clone(), line.clone(), (v.0.clone(), v.1.clone(), v.2.clone()), p.clone(), title.clone());
                    move |t: &str| {
                        title.set_text(&format!("PULL REQUEST · {} → {t}", d.branch));
                        let (text, accent) = match crate::dev::repo::pr_blocker(&d, t) {
                            Some(why) => (why, "orange"),
                            None => (format!("Lista: «{}» entrará en «{t}». Se abre la comparación en GitHub para escribir la PR.", d.branch), "green"),
                        };
                        state.set_text(&text);
                        set_accent(&state, Some(accent));
                        line.foreach(|w| line.remove(w));
                        line.pack_start(&big("emblem-shared-symbolic", "Crear PR", None, (&v.0, &v.1, &v.2), Cmd::GitPr(p.clone(), t.to_string())), false, false, 0);
                        line.show_all();
                    }
                };
                show(&target.borrow());
                let t2 = target.clone();
                to.connect_changed(move |c| {
                    if let Some(id) = c.active_id() {
                        *t2.borrow_mut() = id.to_string();
                        show(&id);
                    }
                });
                add(fold(title.upcast_ref(), body.upcast_ref(), "pr", true, open).upcast_ref());
            }

            // GitHub: sus PR y su CI
            if !prs.is_empty() || !ci.is_empty() {
                let body = vbox(4);
                for it in ci {
                    let (icon, accent, what) = match it.state.as_str() {
                        "SUCCESS" => ("emblem-ok-symbolic", Some("green"), "pasó".to_string()),
                        "FAILURE" => ("dialog-error-symbolic", Some("red"), it.failed.as_ref().map_or("falló".into(), |f| format!("falló en {}", f.check))),
                        _ => ("emblem-synchronizing-symbolic", Some("orange"), format!("{} de {}", it.done, it.total)),
                    };
                    let url = it.url.clone().unwrap_or_default();
                    let c2 = cmd.clone();
                    let click = (!url.is_empty()).then(|| Box::new(move || send(&c2, Cmd::OpenWeb(url.clone()))) as Box<dyn Fn()>);
                    body.pack_start(&row(icon, &format!("CI · {}", it.branch), &what, accent, click, None), false, false, 0);
                }
                for pr in prs {
                    let (sub, accent) = crate::dev::github::describe(pr, true, now as i64);
                    let (c2, repo, num) = (cmd.clone(), pr.repo.clone(), pr.num);
                    let click = Box::new(move || send(&c2, Cmd::PrOpen(repo.clone(), num))) as Box<dyn Fn()>;
                    body.pack_start(&row("emblem-shared-symbolic", &pr.title, &sub, accent, Some(click), None), false, false, 0);
                }
                let title = label(&format!("GITHUB · {} PR", prs.len()), Some("section"));
                add(fold(title.upcast_ref(), body.upcast_ref(), "github", true, open).upcast_ref());
            }
        });
    }
}

/// Doble clic para lo que no se deshace: el primero pide confirmación y caduca a los `secs`.
#[derive(Clone, Default)]
struct Confirm(Rc<RefCell<Option<(String, std::time::Instant)>>>);

impl Confirm {
    /// `true` si ya estaba pedida (segundo clic); si no, la pide.
    fn ask(&self, key: &str, secs: u64) -> bool {
        let mut c = self.0.borrow_mut();
        if c.as_ref().is_some_and(|(k, t)| k == key && t.elapsed().as_secs() < secs) {
            *c = None;
            return true;
        }
        *c = Some((key.into(), std::time::Instant::now()));
        false
    }

    fn pending(&self, secs: u64) -> Option<String> {
        self.0.borrow().as_ref().filter(|(_, t)| t.elapsed().as_secs() < secs).map(|(k, _)| k.clone())
    }

    fn clear(&self) {
        self.0.borrow_mut().take();
    }
}

fn ctrl(icon: &str, tip: &str, f: impl Fn() + 'static) -> gtk::Button {
    let b = button("ctrl", None, Some(tip));
    b.add(&icon_image(icon, 0));
    b.connect_clicked(move |_| f());
    b
}

struct ServersView {
    frame: Frame,
    cmd: OnCmd,
    list: List<(DevServers, (Vec<crate::dev::servers::Port>, bool, Option<bool>))>,
    hint: Label,
    confirm: Confirm,
    /// Desplegables abiertos o cerrados por el usuario.
    open: Rc<RefCell<HashMap<String, bool>>>,
}

type DevServers = (
    Vec<crate::dev::servers::ServerItem>,
    Vec<crate::dev::servers::DockerGroup>,
    Vec<(usize, crate::dev::servers::Recent)>,
);

impl ServersView {
    fn new(cmd: &OnCmd) -> Self {
        let scan = icon_button("view-refresh-symbolic", "Escanear puertos ahora (servidores y Docker)", cmd, Cmd::ServersScan);
        let frame = Frame::new(cmd, "Servidores locales", "home", Some(scan.upcast_ref()));
        let list = List::new(2);
        frame.add(&scroller(&list.area, 380));
        let hint = label("", Some("dim small"));
        hint.set_xalign(0.5);
        hint.set_line_wrap(true);
        frame.add(&hint);
        Self { frame, cmd: cmd.clone(), list, hint, confirm: Confirm::default(), open: Rc::default() }
    }
}

/// Desplegable que recuerda si estaba abierto entre repintados de la lista.
fn fold(title: &Widget, child: &Widget, key: &str, default: bool, open: &Rc<RefCell<HashMap<String, bool>>>) -> gtk::Expander {
    let e = gtk::Expander::new(None);
    e.set_label_widget(Some(title));
    e.add(child);
    e.set_expanded(open.borrow().get(key).copied().unwrap_or(default));
    let (open, key) = (open.clone(), key.to_string());
    e.connect_expanded_notify(move |e| {
        open.borrow_mut().insert(key.clone(), e.is_expanded());
    });
    e
}

fn info(b: &gtk::Box, text: &str) {
    let l = plain(text, "dim small");
    l.set_line_wrap(true);
    l.set_xalign(0.0);
    b.pack_start(&l, false, false, 0);
}

fn big_line() -> gtk::Box {
    let line = gtk::Box::new(Orientation::Horizontal, 8);
    line.set_halign(Align::Center);
    line
}

/// Botón grande como los de Energía. Con `ask` (clave, aviso), el primer clic lo pone en rojo
/// con «¿Seguro?» y solo el segundo, antes de 6 s, manda `c`.
fn big(icon: &str, text: &str, ask: Option<(String, String)>, v: (&OnCmd, &Confirm, &Label), c: Cmd) -> gtk::Button {
    let b = button("big", None, Some(text));
    let inner = vbox(4);
    inner.pack_start(&icon_image(icon, 22), false, false, 0);
    let lb = plain(text, "small");
    lb.set_xalign(0.5);
    inner.pack_start(&lb, false, false, 0);
    b.add(&inner);
    let (cmd, confirm, hint, text) = (v.0.clone(), v.1.clone(), v.2.clone(), text.to_string());
    b.connect_clicked(move |b| {
        if let Some((key, msg)) = &ask {
            if !confirm.ask(key, 6) {
                b.style_context().add_class("confirm");
                lb.set_text("¿Seguro?");
                hint.set_text(msg);
                let (b, lb, text) = (b.clone(), lb.clone(), text.clone());
                gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(6), move || {
                    b.style_context().remove_class("confirm");
                    lb.set_text(&text);
                });
                return;
            }
            hint.set_text("");
        }
        send(&cmd, c.clone());
    });
    b
}

/// Botón que pide confirmación: el primer clic avisa en `hint`, el segundo manda `c`.
fn confirm_button(icon: &str, tip: &str, key: String, ask: String, view: (&OnCmd, &Confirm, &Label), c: Cmd) -> gtk::Button {
    let (cmd, confirm, hint) = (view.0.clone(), view.1.clone(), view.2.clone());
    ctrl(icon, tip, move || {
        if confirm.ask(&key, 6) {
            hint.set_text("");
            send(&cmd, c.clone());
        } else {
            hint.set_text(&ask);
        }
    })
}

impl View for ServersView {
    frame!();

    fn leave(&self) {
        self.confirm.clear();
    }

    fn waiting(&self) -> bool {
        self.confirm.pending(6).is_some()
    }

    fn render(&self, c: &LiveCtx) {
        let d = &c.dev;
        if self.confirm.pending(6).is_none() {
            self.hint.set_text(&d.hint);
        }
        let logs = c.features.iter().any(|(k, on)| *k == "containers" && *on);
        let data = ((d.servers.clone(), d.docker.clone(), d.stopped.clone()), (d.ports.clone(), logs, d.dockerd));
        let v = (&self.cmd, &self.confirm, &self.hint);
        let (h24, open) = (c.clock24, &self.open);
        let home = gtk::glib::home_dir().display().to_string();
        let tilde = |p: &str| if p.starts_with(&home) { p.replacen(&home, "~", 1) } else { p.to_string() };
        self.list.fill(data, |((rows, docker, stopped), (ports, logs, dockerd)), add| {
            // puertos ocupados ahora: para decir cuál le tocaría a un servidor detenido
            let busy: std::collections::BTreeSet<u16> =
                rows.iter().map(|s| s.port).chain(docker.iter().flat_map(|g| g.ports.iter().copied())).chain(ports.iter().map(|p| p.port)).collect();
            let who = |p: u16| {
                rows.iter().find(|s| s.port == p).map(|s| s.name.clone())
                    .or_else(|| docker.iter().find(|g| g.ports.contains(&p)).map(|g| g.name.clone()))
                    .or_else(|| ports.iter().find(|x| x.port == p).and_then(|x| x.comm.clone()))
                    .unwrap_or_else(|| "otro programa".into())
            };
            let dev = vbox(4);
            for s in rows {
                let mut sub = format!(":{} · {} · {}", s.port, s.kind, tilde(&s.cwd).rsplit('/').next().unwrap_or(""));
                if let Some(t) = s.started {
                    sub.push_str(&format!(" · desde las {}", hm(t, h24)));
                }
                let det = vbox(6);
                info(&det, &format!("Carpeta: {}", tilde(&s.cwd)));
                info(&det, &format!("Orden: {}", s.launch.as_ref().map_or(s.cmd.clone(), |l| l.join(" "))));
                let line = big_line();
                line.pack_start(&big("web-browser-symbolic", "Abrir", None, v, Cmd::OpenWeb(s.url.clone())), false, false, 0);
                if s.mine {
                    if s.launch.is_some() {
                        let ask = format!("Vuelve a pulsar para reiniciar el servidor del :{}", s.port);
                        line.pack_start(&big("view-refresh-symbolic", "Reiniciar", Some((format!("restart:{}", s.port), ask)), v, Cmd::ServerRestart(s.port)), false, false, 0);
                    }
                    let ask = format!("Vuelve a pulsar para detenerlo; la isla recuerda cómo volver a lanzarlo");
                    line.pack_start(&big("process-stop-symbolic", "Detener", Some((format!("stop:{}", s.port), ask)), v, Cmd::ServerStop(s.port)), false, false, 0);
                } else {
                    info(&det, "Es de otro usuario: solo puedes abrirlo");
                }
                det.pack_start(&line, false, false, 0);
                let title = row("network-server-symbolic", &s.name, &sub, s.mine.then_some("green"), None, None);
                dev.pack_start(&fold(title.upcast_ref(), det.upcast_ref(), &format!("s:{}", s.port), false, open), false, false, 0);
            }
            for g in docker {
                let n = g.containers.len();
                let what = if n <= 3 { g.services.join(", ") } else { format!("{n} contenedores") };
                let port = g.port.map(|p| format!(":{p}")).unwrap_or_default();
                let sub: Vec<&str> = [port.as_str(), g.kind.as_str(), what.as_str()].into_iter().filter(|x| !x.is_empty()).collect();
                let det = vbox(6);
                info(&det, &format!("Contenedores: {}", g.containers.join(", ")));
                if !g.images.is_empty() {
                    info(&det, &format!("Imágenes: {}", g.images.join(", ")));
                }
                let line = big_line();
                if let Some(u) = &g.url {
                    line.pack_start(&big("web-browser-symbolic", "Abrir", None, v, Cmd::OpenWeb(u.clone())), false, false, 0);
                }
                if *logs {
                    line.pack_start(&big("utilities-terminal-symbolic", "Logs", None, v, Cmd::DockerLogs(g.key.clone())), false, false, 0);
                }
                let ask = format!("Vuelve a pulsar para reiniciar {} (docker restart)", g.name);
                line.pack_start(&big("view-refresh-symbolic", "Reiniciar", Some((format!("drestart:{}", g.key), ask)), v, Cmd::DockerRestart(g.key.clone())), false, false, 0);
                let ask = format!("Vuelve a pulsar para detener {} (docker stop); la isla lo recuerda", g.name);
                line.pack_start(&big("process-stop-symbolic", "Detener", Some((format!("dstop:{}", g.key), ask)), v, Cmd::DockerStop(g.key.clone())), false, false, 0);
                det.pack_start(&line, false, false, 0);
                let title = row("application-x-addon-symbolic", &g.name, &sub.join(" · "), Some("green"), None, None);
                dev.pack_start(&fold(title.upcast_ref(), det.upcast_ref(), &format!("d:{}", g.key), false, open), false, false, 0);
            }
            for (i, r) in stopped {
                let cwd = r.cwd.clone().unwrap_or_default();
                let folder = cwd.trim_end_matches('/').rsplit('/').next().unwrap_or(&cwd).to_string();
                let n = r.docker.len();
                let det = vbox(6);
                let mut sub = vec!["detenido".to_string()];
                if n > 0 {
                    info(&det, &format!("docker start {}", r.docker.join(" ")));
                } else {
                    info(&det, &format!("Carpeta: {}", tilde(&cwd)));
                    info(&det, &format!("Orden: {}", r.argv.join(" ")));
                }
                if let Some(p) = r.port {
                    let next = crate::dev::servers::next_free(p, &busy);
                    if next == p {
                        sub.push(format!(":{p} libre"));
                        info(&det, &format!("Volverá al :{p}, que está libre"));
                    } else {
                        sub.push(format!(":{p} ocupado → :{next}"));
                        info(&det, &format!("El :{p} lo usa {}: le tocaría el :{next} (si busca el siguiente libre, como Vite)", who(p)));
                    }
                }
                let line = big_line();
                line.pack_start(&big("media-playback-start-symbolic", "Iniciar", None, v, Cmd::Relaunch(*i)), false, false, 0);
                line.pack_start(&big("edit-delete-symbolic", "Olvidar", None, v, Cmd::Forget(*i)), false, false, 0);
                det.pack_start(&line, false, false, 0);
                let name = if r.name.is_empty() { &folder } else { &r.name };
                if n == 0 && !folder.is_empty() && folder != *name {
                    sub.push(folder.clone());
                }
                let icon = if n > 0 { "application-x-addon-symbolic" } else { "network-server-symbolic" };
                let title = row(icon, name, &sub.join(" · "), None, None, None);
                let key = format!("r:{}:{}", r.name, cwd);
                dev.pack_start(&fold(title.upcast_ref(), det.upcast_ref(), &key, false, open), false, false, 0);
            }
            let n_dev = rows.len() + docker.len();
            if n_dev + stopped.len() == 0 {
                dev.pack_start(&empty("No hay servidores de desarrollo"), false, false, 0);
            }
            let title = label(&format!("DESARROLLO · {n_dev} en marcha · {} detenidos", stopped.len()), Some("section"));
            add(fold(title.upcast_ref(), dev.upcast_ref(), "dev", true, open).upcast_ref());

            if !ports.is_empty() {
                let sys = vbox(4);
                for p in ports {
                    let who = match (&p.comm, p.pid) {
                        (Some(c), Some(pid)) => format!("{c} · pid {pid}"),
                        _ => "otro usuario o el sistema".into(),
                    };
                    let sub = format!("{who} · {}", if p.public { "abierto a la red" } else { "solo este equipo" });
                    let extra = gtk::Box::new(Orientation::Horizontal, 2);
                    let url = format!("http://localhost:{}", p.port);
                    extra.pack_start(&icon_button("web-browser-symbolic", "Abrir en el navegador", v.0, Cmd::OpenWeb(url)), false, false, 0);
                    if p.pid.is_some() {
                        let ask = format!("Vuelve a pulsar ■ para cerrar el programa del puerto {}", p.port);
                        let b = confirm_button("process-stop-symbolic", "Cerrar el programa (pide confirmación)", format!("kill:{}", p.port), ask, v, Cmd::PortKill(p.port));
                        extra.pack_start(&b, false, false, 0);
                    }
                    let r = row("network-transmit-receive-symbolic", &format!(":{}", p.port), &sub, p.public.then_some("orange"), None, Some(extra.upcast_ref()));
                    sys.pack_start(&r, false, false, 0);
                }
                let title = label(&format!("SISTEMA · {} puertos", ports.len()), Some("section"));
                add(fold(title.upcast_ref(), sys.upcast_ref(), "sys", false, open).upcast_ref());
            }

            if let Some(on) = dockerd {
                let det = vbox(6);
                let line = big_line();
                if *on {
                    let n: usize = docker.iter().map(|g| g.containers.len()).sum();
                    info(&det, &format!("Suspenderlo detiene sus {n} contenedores y libera su memoria. Pide tu contraseña."));
                    let ask = "Vuelve a pulsar para suspender Docker y sus contenedores".to_string();
                    line.pack_start(&big("media-playback-pause-symbolic", "Suspender", Some(("dockerd".into(), ask)), v, Cmd::Dockerd(false)), false, false, 0);
                } else {
                    info(&det, "Suspendido: no gasta memoria. Reanúdalo cuando lo necesites.");
                    line.pack_start(&big("media-playback-start-symbolic", "Reanudar", None, v, Cmd::Dockerd(true)), false, false, 0);
                }
                det.pack_start(&line, false, false, 0);
                let title = label(&format!("DOCKER · {}", if *on { "en marcha" } else { "suspendido" }), Some("section"));
                add(fold(title.upcast_ref(), det.upcast_ref(), "dockerd", true, open).upcast_ref());
            }
        });
    }
}

struct ProjectsView {
    frame: Frame,
    cmd: OnCmd,
    list: List<(crate::pages::data::DevInfo, Option<String>, bool)>,
    msg: Label,
    entry: gtk::Entry,
    confirm: Confirm,
    open: Rc<RefCell<HashMap<String, bool>>>,
}

/// Diálogo del escritorio para elegir una carpeta.
fn choose_folder(b: &gtk::Button, title: &str, accept: &str) -> Option<String> {
    let win = b.toplevel().and_then(|w| w.downcast::<gtk::Window>().ok());
    let action = gtk::FileChooserAction::SelectFolder;
    let dlg = gtk::FileChooserNative::new(Some(title), win.as_ref(), action, Some(accept), Some("Cancelar"));
    let got = (dlg.run() == gtk::ResponseType::Accept).then(|| dlg.filename()).flatten();
    dlg.destroy();
    got.map(|p| p.display().to_string())
}

/// Repos de GitHub a la vista antes de «Ver más».
const REMOTE_TOP: usize = 10;

const PJ_HINT: &str = "Puedes agregar un repo o una carpeta que contenga varios";

impl ProjectsView {
    fn new(cmd: &OnCmd) -> Self {
        let refresh = icon_button("view-refresh-symbolic", "Actualizar (incluye git fetch)", cmd, Cmd::GitRefresh);
        let frame = Frame::new(cmd, "Proyectos", "home", Some(refresh.upcast_ref()));
        let body = vbox(2);
        let list = List::new(2);
        body.pack_start(&list.area, false, false, 0);
        let line = gtk::Box::new(Orientation::Horizontal, 6);
        line.set_margin_top(4);
        let entry = gtk::Entry::new();
        entry.set_placeholder_text(Some("Agregar carpeta, p. ej. ~/proyectos"));
        line.pack_start(&entry, true, true, 0);
        let choose = button("ctrl", None, Some("Elegir carpeta…"));
        choose.add(&icon_image("folder-open-symbolic", 0));
        line.pack_start(&choose, false, false, 0);
        let add = button("chip", Some("Agregar"), None);
        line.pack_start(&add, false, false, 0);
        body.pack_start(&line, false, false, 0);
        let msg = label(PJ_HINT, Some("dim small"));
        msg.set_line_wrap(true);
        body.pack_start(&msg, false, false, 0);
        frame.add(&scroller(&body, 470));
        let submit = {
            let c = cmd.clone();
            move |e: &gtk::Entry| {
                let t = e.text().trim().to_string();
                e.set_text("");
                send(&c, Cmd::GitAddFolder(t));
            }
        };
        let s = submit.clone();
        entry.connect_activate(move |e| s(e));
        let e = entry.clone();
        add.connect_clicked(move |_| submit(&e));
        let c = cmd.clone();
        choose.connect_clicked(move |b| {
            if let Some(p) = choose_folder(b, "Carpeta a vigilar", "Vigilar") {
                send(&c, Cmd::GitAddFolder(p));
            }
        });
        Self { frame, cmd: cmd.clone(), list, msg, entry, confirm: Confirm::default(), open: Rc::default() }
    }
}

impl View for ProjectsView {
    frame!();

    fn leave(&self) {
        self.confirm.clear();
        self.entry.set_text("");
    }

    fn waiting(&self) -> bool {
        self.confirm.pending(8).is_some()
    }

    fn render(&self, c: &LiveCtx) {
        let d = &c.dev;
        let pending = self.confirm.pending(8);
        match d.git_msg.as_ref().or(d.gh.msg.as_ref()) {
            _ if pending.is_some() => {}
            Some((t, a)) => {
                self.msg.set_text(t);
                set_accent(&self.msg, Some(a));
            }
            None => self.msg.set_text(PJ_HINT),
        }
        let gh_on = c.features.iter().any(|(k, on)| *k == "github" && *on);
        let (cmd, confirm, msg, now) = (self.cmd.clone(), self.confirm.clone(), self.msg.clone(), c.now);
        // pide confirmación: el primer clic cambia el botón por «¿Seguro?»
        let danger = move |key: String, icon: &str, tip: &str, ask: String, c: Cmd, pending: &Option<String>| -> gtk::Button {
            let (cmd, confirm, msg, k) = (cmd.clone(), confirm.clone(), msg.clone(), key.clone());
            let b = if pending.as_deref() == Some(key.as_str()) {
                let b = button("chip danger", Some("¿Seguro?"), Some(tip));
                set_class(&b, "confirm", true);
                b
            } else {
                let b = button("ctrl", None, Some(tip));
                b.add(&icon_image(icon, 0));
                b
            };
            b.connect_clicked(move |_| {
                if confirm.ask(&k, 8) {
                    send(&cmd, c.clone());
                } else {
                    msg.set_text(&ask);
                    set_accent(&msg, Some("orange")); // el próximo repintado cambia el botón por «¿Seguro?»
                }
            });
            b
        };
        let pr_act = |p: &crate::dev::github::Pr, action: &'static str, icon: &str, tip: &str, pending: &Option<String>| {
            let ask = format!("{tip} {}#{}: pulsa «¿Seguro?»", p.repo, p.num);
            danger(format!("{action}:{}", p.url), icon, tip, ask, Cmd::PrAction(p.repo.clone(), p.num, action), pending)
        };
        let open = self.cmd.clone();
        let folds = &self.open;
        self.list.fill((d.clone(), pending, gh_on), |(d, pending, gh_on), add| {
            let g = &d.gh;
            let now_i = now as i64;
            let pr_row = |p: &crate::dev::github::Pr, mine: bool, extra: Option<gtk::Box>| {
                let (sub, accent) = crate::dev::github::describe(p, mine, now_i);
                let (c2, repo, num) = (open.clone(), p.repo.clone(), p.num);
                let click = Box::new(move || send(&c2, Cmd::PrOpen(repo.clone(), num))) as Box<dyn Fn()>;
                let w = row("emblem-shared-symbolic", &p.title, &sub, accent, Some(click), extra.as_ref().map(|e| e.upcast_ref()));
                w.set_tooltip_text(Some("Pulsa para ver el detalle de la PR"));
                w
            };
            let mine_actions = |p: &crate::dev::github::Pr| {
                let extra = gtk::Box::new(Orientation::Horizontal, 2);
                if g.busy.contains(&p.url) {
                    extra.pack_start(&working("Enviando…"), false, false, 0);
                } else {
                    if p.review.as_deref() == Some("APPROVED") && !p.draft {
                        extra.pack_start(&pr_act(p, "merge", "object-merge-symbolic", "Fusionar", pending), false, false, 0);
                    }
                    extra.pack_start(&pr_act(p, "close", "window-close-symbolic", "Cerrar", pending), false, false, 0);
                }
                extra
            };
            let deploy_row = |dp: &crate::dev::deploys::Deploy| {
                let (icon, accent) = match dp.state.as_str() {
                    "SUCCESS" => ("emblem-ok-symbolic", Some("green")),
                    "FAILURE" | "ERROR" => ("dialog-error-symbolic", Some("red")),
                    "IN_PROGRESS" | "QUEUED" | "PENDING" | "WAITING" => ("emblem-synchronizing-symbolic", Some("orange")),
                    _ => ("emblem-default-symbolic", None),
                };
                let state = match dp.state.as_str() {
                    "SUCCESS" => "listo",
                    "FAILURE" | "ERROR" => "falló",
                    "INACTIVE" => "reemplazado",
                    _ if crate::dev::deploys::stuck(dp, now_i) => "sin noticias",
                    _ => "en curso",
                };
                let sub = format!("{} · {state} · {}", dp.env, crate::dev::fmt::ago_long(dp.changed as i64, now_i));
                let (c2, url) = (open.clone(), dp.url.clone());
                let click = Box::new(move || send(&c2, Cmd::OpenWeb(url.clone()))) as Box<dyn Fn()>;
                let w = row(icon, &dp.name, &sub, accent, Some(click), None);
                if !dp.commit.is_empty() {
                    w.set_tooltip_text(Some(&dp.commit));
                }
                w
            };
            let section = |text: String| {
                let h = label(&text, Some("section"));
                h.set_margin_top(6);
                h
            };

            // GitHub: cuenta y lo que espera por ti
            if *gh_on {
                let note = match g.state {
                    "nogh" => Some("Instala la herramienta gh para ver tus PR"),
                    "noauth" => Some("Inicia sesión en una terminal: gh auth login"),
                    "error" => Some("No se pudo consultar GitHub (¿sin conexión?)"),
                    "loading" if g.updated.is_none() => Some("Consultando GitHub…"),
                    _ => None,
                };
                if let Some(n) = note {
                    add(label(n, Some("dim small")).upcast_ref());
                }
                if g.accounts.len() > 1 {
                    let line = gtk::Box::new(Orientation::Horizontal, 4);
                    for a in &g.accounts {
                        let active = g.login.as_deref() == Some(a.as_str());
                        let text = if active { format!("✓ @{a}") } else { format!("@{a}") };
                        let b = cmd_button("chip", &text, &open, Cmd::GhSwitch(a.clone()));
                        b.set_tooltip_text(Some(if active { "Cuenta activa" } else { "Usar esta cuenta" }));
                        set_class(&b, "on", active);
                        line.pack_start(&b, false, false, 0);
                    }
                    add(line.upcast_ref());
                    if let Some(a) = &g.login {
                        let l = label(&format!("Activa: @{a} · sus PR y despliegues, bajar y subir"), Some("dim small"));
                        set_accent(&l, Some("blue"));
                        add(l.upcast_ref());
                    }
                }
                if !g.review.is_empty() {
                    add(section(format!("TE PIDEN REVISIÓN · {}", g.review.len())).upcast_ref());
                }
                for p in &g.review {
                    let extra = gtk::Box::new(Orientation::Horizontal, 2);
                    if g.busy.contains(&p.url) {
                        extra.pack_start(&working("Enviando…"), false, false, 0);
                    } else {
                        extra.pack_start(&pr_act(p, "approve", "emblem-ok-symbolic", "Aprobar", pending), false, false, 0);
                    }
                    add(pr_row(p, false, Some(extra)).upcast_ref());
                }
            }

            // cada repo con su git, sus PR, su CI y sus despliegues
            let slugs: Vec<&str> = d.repos.iter().filter_map(|s| s.slug.as_deref()).collect();
            if !d.repos.is_empty() {
                let dirty = d.repos.iter().filter(|s| s.error.is_none() && crate::dev::gitwatch::summary(s) != "al día").count();
                let extra = if dirty > 0 { format!(" · {dirty} con pendientes") } else { String::new() };
                add(section(format!("REPOS · {}{extra}", d.repos.len())).upcast_ref());
            }
            for s in &d.repos {
                let ask = format!("¿Desconectar {}? La isla dejará de vigilarlo. Pulsa «¿Seguro?»", s.name);
                let rm = danger(format!("repo:{}", s.path), "window-close-symbolic", "Desconectar de la isla", ask, Cmd::GitDisconnect(s.path.clone()), pending);
                if let Some(err) = &s.error {
                    add(row("dialog-warning-symbolic", &s.name, err, Some("red"), None, Some(rm.upcast_ref())).upcast_ref());
                    continue;
                }
                let slug = s.slug.as_deref();
                let mine: Vec<_> = g.mine.iter().filter(|p| Some(p.repo.as_str()) == slug).collect();
                let theirs: Vec<_> = g.theirs.iter().filter(|p| Some(p.repo.as_str()) == slug).collect();
                let ci: Vec<_> = d.ci.iter().filter(|it| Some(it.slug.as_str()) == slug).collect();

                let text = crate::dev::gitwatch::summary(s);
                let ci_bad = ci.iter().any(|it| it.state == "FAILURE");
                let accent = if s.conflicts > 0 || ci_bad {
                    Some("red")
                } else if s.behind > 0 {
                    Some("blue")
                } else if s.staged + s.modified + s.untracked > 0 || s.ahead > 0 {
                    Some("orange")
                } else {
                    None
                };
                let mut sub: Vec<String> = s.kind.iter().cloned().collect();
                sub.push(s.branch.clone().unwrap_or_else(|| "?".into()));
                sub.push(text.clone());
                let n_pr = mine.len() + theirs.len();
                if n_pr > 0 {
                    sub.push(format!("{n_pr} PR"));
                }
                if let Some(it) = ci.iter().find(|it| Some(&it.branch) == s.branch.as_ref()) {
                    sub.push(match it.state.as_str() {
                        "SUCCESS" => "CI ✓".into(),
                        "FAILURE" => "CI ✗".into(),
                        _ => format!("CI {}/{}", it.done, it.total),
                    });
                }
                let syncing = d.syncing.iter().find(|(p, _)| *p == s.path).map(|(_, op)| *op);
                if let Some(op) = syncing {
                    sub.push(match op { "pull" => "bajando…", "push" => "subiendo…", _ => "trabajando…" }.into());
                }

                // a la vista: bajar y subir sin entrar
                let extra = gtk::Box::new(Orientation::Horizontal, 2);
                if syncing.is_some() {
                    extra.pack_start(&working(""), false, false, 0);
                } else {
                    if s.behind > 0 {
                        extra.pack_start(&icon_button("go-down-symbolic", &format!("Bajar {} (git pull --ff-only)", s.behind), &open, Cmd::GitSync(s.path.clone(), "pull")), false, false, 0);
                    }
                    if s.ahead > 0 || (s.upstream.is_none() && s.slug.is_some()) {
                        extra.pack_start(&icon_button("go-up-symbolic", "Subir (git push)", &open, Cmd::GitSync(s.path.clone(), "push")), false, false, 0);
                    }
                }
                extra.pack_start(&rm, false, false, 0);
                let icon = if text == "al día" && !ci_bad { "emblem-ok-symbolic" } else { "document-edit-symbolic" };
                let (c2, path) = (open.clone(), s.path.clone());
                let click = Box::new(move || send(&c2, Cmd::RepoOpen(path.clone()))) as Box<dyn Fn()>;
                let w = row(icon, &s.name, &sub.join(" · "), accent, Some(click), Some(extra.upcast_ref()));
                w.set_tooltip_text(Some(&format!("{}\nPulsa para ver ramas, cambios e historial", crate::dev::gitwatch::short(&s.path))));
                add(w.upcast_ref());
            }
            if d.repos.is_empty() {
                add(&empty(if d.git_updated.is_some() { "No hay repos en las carpetas vigiladas" } else { "Buscando repos…" }));
            }

            // tus repos de GitHub que aún no están en este equipo: plegado, y dentro un desplegable por cuenta
            let is_active = |a: &str| g.login.as_deref() == Some(a);
            let mut remote: Vec<_> = g.repos.iter().map(|(a, v)| (a, crate::dev::github::without_copy(v, &slugs))).filter(|(_, v)| !v.is_empty()).collect();
            remote.sort_by_key(|(a, _)| !is_active(a)); // la activa, primero
            if *gh_on && !remote.is_empty() {
                let clone_row = |login: &str, r: &crate::dev::github::Remote| {
                    let own = r.slug.strip_prefix(login).and_then(|s| s.strip_prefix('/'));
                    let mut sub: Vec<String> = Vec::new();
                    if r.private {
                        sub.push("privado".into());
                    }
                    if r.archived {
                        sub.push("archivado".into());
                    }
                    sub.push(crate::dev::fmt::ago_long(r.pushed, now_i));
                    if !r.desc.is_empty() {
                        sub.push(r.desc.clone());
                    }
                    let extra: Widget = if g.cloning.contains(&r.slug) {
                        working("Clonando…").upcast()
                    } else {
                        let b = cmd_button("chip", "Clonar", &open, Cmd::GhClone(login.into(), r.slug.clone()));
                        b.set_tooltip_text(Some(&format!("Clonar en {} con @{login}", g.clone_dir)));
                        set_class(&b, "on", is_active(login));
                        b.upcast()
                    };
                    let (c2, url) = (open.clone(), format!("https://github.com/{}", r.slug));
                    let click = Box::new(move || send(&c2, Cmd::OpenWeb(url.clone()))) as Box<dyn Fn()>;
                    let w = row("folder-remote-symbolic", own.unwrap_or(&r.slug), &sub.join(" · "), None, Some(click), Some(&extra));
                    w.set_tooltip_text(Some(&format!("{}\nPulsa para verlo en GitHub", r.slug)));
                    w
                };
                let body = vbox(4);
                let line = gtk::Box::new(Orientation::Horizontal, 6);
                line.pack_start(&label(&format!("Se clonan en {}", g.clone_dir), Some("dim small")), true, true, 0);
                let pick = button("chip", Some("Cambiar carpeta"), None);
                let c2 = open.clone();
                pick.connect_clicked(move |b| {
                    if let Some(p) = choose_folder(b, "Carpeta donde clonar", "Elegir") {
                        send(&c2, Cmd::GhCloneDir(p));
                    }
                });
                line.pack_start(&pick, false, false, 0);
                body.pack_start(&line, false, false, 0);
                for (login, repos) in &remote {
                    let mine = vbox(4);
                    for r in repos.iter().take(REMOTE_TOP) {
                        mine.pack_start(&clone_row(login, r), false, false, 0);
                    }
                    if repos.len() > REMOTE_TOP {
                        let more = vbox(4);
                        for r in &repos[REMOTE_TOP..] {
                            more.pack_start(&clone_row(login, r), false, false, 0);
                        }
                        let title = label(&format!("Ver {} más", repos.len() - REMOTE_TOP), Some("dim small"));
                        let key = format!("remote-more:{login}");
                        mine.pack_start(&fold(title.upcast_ref(), more.upcast_ref(), &key, false, folds), false, false, 0);
                    }
                    let tag = if is_active(login) { " · activa" } else { "" };
                    let title = label(&format!("@{login} · {}{tag}", repos.len()), Some("subtitle"));
                    set_accent(&title, is_active(login).then_some("blue"));
                    let key = format!("remote:{login}");
                    // con una sola cuenta basta el primer clic
                    let f = fold(title.upcast_ref(), mine.upcast_ref(), &key, remote.len() == 1, folds);
                    f.set_margin_start(8);
                    body.pack_start(&f, false, false, 0);
                }
                // un repo compartido por dos cuentas sale en las dos, pero cuenta una vez
                let all: std::collections::HashSet<&str> = remote.iter().flat_map(|(_, v)| v.iter().map(|r| r.slug.as_str())).collect();
                let title = label(&format!("TUS REPOS EN GITHUB · {} sin clonar", all.len()), Some("section"));
                add(fold(title.upcast_ref(), body.upcast_ref(), "remote", false, folds).upcast_ref());
            }

            // GitHub sin copia local
            if *gh_on {
                let local = |r: &str| slugs.contains(&r);
                let away: Vec<_> = g.mine.iter().map(|p| (p, true)).chain(g.theirs.iter().map(|p| (p, false))).filter(|(p, _)| !local(&p.repo)).collect();
                let away_dp: Vec<_> = g.active.iter().chain(g.recent.iter()).filter(|dp| !local(&dp.repo)).collect();
                if !away.is_empty() || !away_dp.is_empty() {
                    let body = vbox(4);
                    for (p, mine) in &away {
                        let extra = mine.then(|| mine_actions(p));
                        body.pack_start(&pr_row(p, *mine, extra), false, false, 0);
                    }
                    for dp in &away_dp {
                        body.pack_start(&deploy_row(dp), false, false, 0);
                    }
                    let title = label(&format!("EN GITHUB, SIN COPIA AQUÍ · {}", away.len() + away_dp.len()), Some("section"));
                    add(fold(title.upcast_ref(), body.upcast_ref(), "away", true, folds).upcast_ref());
                }
                if !g.merged.is_empty() {
                    let body = vbox(4);
                    for p in g.merged.iter().take(5) {
                        body.pack_start(&pr_row(p, true, None), false, false, 0);
                    }
                    let title = label("FUSIONADAS ESTA SEMANA", Some("section"));
                    add(fold(title.upcast_ref(), body.upcast_ref(), "merged", false, folds).upcast_ref());
                }
                if !g.inbox.is_empty() {
                    let body = vbox(4);
                    for i in g.inbox.iter().take(10) {
                        let sub = [i.repo.as_str(), i.kind.as_str(), i.reason.as_str()].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" · ");
                        let (c2, url) = (open.clone(), i.url.clone());
                        let click = Box::new(move || send(&c2, Cmd::OpenWeb(url.clone()))) as Box<dyn Fn()>;
                        body.pack_start(&row("mail-unread-symbolic", &i.title, &sub, None, Some(click), None), false, false, 0);
                    }
                    let title = label(&format!("BANDEJA · {}", g.inbox.len()), Some("section"));
                    add(fold(title.upcast_ref(), body.upcast_ref(), "inbox", false, folds).upcast_ref());
                }
            }

            // carpetas vigiladas y desconectados
            let body = vbox(4);
            for (f, n) in &d.folders {
                let ask = format!("¿Dejar de vigilar {f}? Pulsa «¿Seguro?» (no se borra nada del disco)");
                let rm = danger(format!("folder:{f}"), "list-remove-symbolic", "Dejar de vigilar", ask, Cmd::GitRemoveFolder(f.clone()), pending);
                let sub = format!("{n} repo{}", if *n == 1 { "" } else { "s" });
                body.pack_start(&row("folder-symbolic", f, &sub, None, None, Some(rm.upcast_ref())), false, false, 0);
            }
            for p in &d.ignored {
                let back = cmd_button("chip", "Volver a conectar", &open, Cmd::GitReconnect(p.clone()));
                let name = p.rsplit('/').next().unwrap_or(p);
                let sub = format!("{} · desconectado", crate::dev::gitwatch::short(p));
                body.pack_start(&row("action-unavailable-symbolic", name, &sub, None, None, Some(back.upcast_ref())), false, false, 0);
            }
            if !d.auto_roots.is_empty() {
                info(&body, &format!("También busco proyectos en {} (sin git fetch)", d.auto_roots.join(", ")));
            }
            let title = label(&format!("CARPETAS VIGILADAS · {}", d.folders.len()), Some("section"));
            add(fold(title.upcast_ref(), body.upcast_ref(), "folders", d.repos.is_empty(), folds).upcast_ref());
        });
    }
}

/// Teams y correo, a partir de sus notificaciones.
pub fn dev4(cmd: &OnCmd) -> Vec<(&'static str, Box<dyn View>)> {
    vec![("ms", Box::new(MsView::new(cmd)))]
}

struct MsView {
    frame: Frame,
    cmd: OnCmd,
    list: List<(Vec<crate::pages::data::NotifRow>, bool)>,
}

impl MsView {
    fn new(cmd: &OnCmd) -> Self {
        let frame = Frame::new(cmd, "Teams y correo", "home", None);
        let list = List::new(2);
        frame.add(&scroller(&list.area, 400));
        let foot = gtk::Box::new(Orientation::Horizontal, 6);
        foot.set_halign(gtk::Align::End);
        foot.pack_start(&cmd_button("chip", "Abrir Teams", cmd, Cmd::OpenTeams), false, false, 0);
        let outlook = crate::dev::microsoft::OUTLOOK_URL.to_string();
        foot.pack_start(&cmd_button("chip", "Abrir Outlook", cmd, Cmd::OpenWeb(outlook)), false, false, 0);
        frame.add(&foot);
        Self { frame, cmd: cmd.clone(), list }
    }
}

impl View for MsView {
    frame!();

    fn render(&self, c: &LiveCtx) {
        let rows: Vec<_> = c.notifs.iter().filter(|n| n.ms.is_some()).cloned().collect();
        let (cmd, now, h24) = (self.cmd.clone(), c.now, c.clock24);
        self.list.fill((rows, h24), |(rows, h24), add| {
            for (kind, title, none) in [
                ("teams", "TEAMS", "Sin mensajes. Aparecen aquí cuando Teams (abierto) te envía una notificación."),
                ("outlook", "CORREO · OUTLOOK", "Sin correos. Aparecen aquí cuando Outlook web (abierto en Chrome) avisa de un correo nuevo."),
            ] {
                let items: Vec<_> = rows.iter().filter(|n| n.ms.as_deref() == Some(kind)).take(8).collect();
                let head = label(&format!("{title} · {}", items.len()), Some("section"));
                head.set_margin_top(if kind == "teams" { 0 } else { 8 });
                add(head.upcast_ref());
                for n in &items {
                    let sub = if n.body.is_empty() { ago(n.time, now, *h24) } else { format!("{} · {}", n.body.replace('\n', " "), ago(n.time, now, *h24)) };
                    let go = if kind == "teams" { Cmd::OpenTeams } else { Cmd::OpenWeb(crate::dev::microsoft::OUTLOOK_URL.into()) };
                    let c2 = cmd.clone();
                    let click = Box::new(move || send(&c2, go.clone())) as Box<dyn Fn()>;
                    let title = if n.summary.is_empty() { &n.app } else { &n.summary };
                    add(row(&n.icon, title, &sub, None, Some(click), None).upcast_ref());
                }
                if items.is_empty() {
                    add(&empty(none));
                }
            }
        });
    }
}

/// Presencia: estado del sensor, pausa, minutos y rostro registrado.
pub fn presence(cmd: &OnCmd) -> Vec<(&'static str, Box<dyn View>)> {
    vec![("presence", Box::new(PresenceView::new(cmd)))]
}

struct PresenceView {
    frame: Frame,
    cmd: OnCmd,
    list: List<(crate::services::presence_rt::PresenceSnap, crate::config::Presence, bool, Option<String>)>,
    confirm: Confirm,
}

impl PresenceView {
    fn new(cmd: &OnCmd) -> Self {
        let frame = Frame::new(cmd, "Presencia", "home", None);
        let list = List::new(4);
        frame.add(&scroller(&list.area, 470));
        Self { frame, cmd: cmd.clone(), list, confirm: Confirm::default() }
    }
}

impl View for PresenceView {
    frame!();

    fn leave(&self) {
        self.confirm.clear();
    }

    fn render(&self, c: &LiveCtx) {
        let on = c.features.iter().any(|(k, v)| *k == "presence" && *v);
        let data = (c.presence.clone(), c.presence_conf.clone(), on, self.confirm.pending(8));
        let (cmd, confirm, now) = (self.cmd.clone(), self.confirm.clone(), c.now);
        self.list.fill(data, |(p, conf, on, pending), add| {
            use crate::identity::presence as pr;
            let accent = match p.state {
                "present" => Some("green"),
                "warning" | "no_cv" | "other" => Some("orange"),
                "locked" | "lock_failed" => Some("red"),
                "paused" | "confirm" => Some("blue"),
                _ => None,
            };
            let mut sub = String::new();
            if let Some(l) = p.left {
                sub = format!("Bloqueo en {} s si no vuelves", l);
            }
            if !*on {
                sub = "Apagada: enciéndela en Más → Presencia (cámara)".into();
            } else if p.state == pr::STATE_NO_CV {
                sub = "Falta OpenCV: sudo apt install python3-opencv opencv-data".into();
            } else if let Some(e) = &p.error {
                sub = e.clone();
            } else if p.state == pr::STATE_PAUSED && conf.paused_until > now {
                sub = format!("Hasta las {}", hm(conf.paused_until, true));
            }
            let title = if *on { pr::presence_label(p.state) } else { "Apagada" };
            add(row("camera-web-symbolic", title, &sub, accent, None, None).upcast_ref());
            if let Some((w, h, rgb)) = &p.thumb {
                let pix = gtk::gdk_pixbuf::Pixbuf::from_bytes(&gtk::glib::Bytes::from(rgb), gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, *w, *h, w * 3);
                let img = gtk::Image::from_pixbuf(Some(&pix));
                add(img.upcast_ref());
                let line = gtk::Box::new(Orientation::Horizontal, 6);
                line.set_halign(gtk::Align::Center);
                line.pack_start(&label("¿Eras tú?", None), false, false, 0);
                line.pack_start(&cmd_button("chip", "Sí", &cmd, Cmd::PresenceAnswer(true)), false, false, 0);
                line.pack_start(&cmd_button("chip", "No", &cmd, Cmd::PresenceAnswer(false)), false, false, 0);
                add(line.upcast_ref());
            }
            if !*on {
                return;
            }
            let head = label("PAUSA", Some("section"));
            head.set_margin_top(6);
            add(head.upcast_ref());
            let line = gtk::Box::new(Orientation::Horizontal, 4);
            if conf.paused_until > now {
                line.pack_start(&cmd_button("chip", "Reanudar", &cmd, Cmd::PresencePause(0)), false, false, 0);
            } else {
                for (t, s) in [("30 min", 1800), ("1 h", 3600), ("Hasta mañana", -1)] {
                    line.pack_start(&cmd_button("chip", t, &cmd, Cmd::PresencePause(s)), false, false, 0);
                }
            }
            add(line.upcast_ref());
            let head = label("BLOQUEAR TRAS", Some("section"));
            head.set_margin_top(6);
            add(head.upcast_ref());
            let line = gtk::Box::new(Orientation::Horizontal, 4);
            for m in [3u32, 5, 10, 15] {
                let b = cmd_button("chip", &format!("{m} min"), &cmd, Cmd::PresenceMinutes(m));
                set_class(&b, "on", conf.minutes == m);
                line.pack_start(&b, false, false, 0);
            }
            add(line.upcast_ref());
            let head = label("HORARIO · SOLO VIGILA ESTOS DÍAS Y HORAS", Some("section"));
            head.set_margin_top(6);
            add(head.upcast_ref());
            let line = gtk::Box::new(Orientation::Horizontal, 3);
            for (i, d) in "LMXJVSD".chars().enumerate() {
                let b = cmd_button("chip", &d.to_string(), &cmd, Cmd::PresenceDay(i as u8));
                set_class(&b, "on", conf.days.contains(&(i as u8)));
                line.pack_start(&b, false, false, 0);
            }
            add(line.upcast_ref());
            for (start, text, value) in [(true, "Desde", &conf.start), (false, "Hasta", &conf.end)] {
                let line = gtk::Box::new(Orientation::Horizontal, 4);
                let l = label(&format!("{text} {value}"), None);
                l.set_width_chars(12);
                l.set_xalign(0.0);
                line.pack_start(&l, false, false, 0);
                for (t, d) in [("−1 h", -60), ("−30", -30), ("+30", 30), ("+1 h", 60)] {
                    line.pack_start(&cmd_button("chip", t, &cmd, Cmd::PresenceTime(start, d)), false, false, 0);
                }
                add(line.upcast_ref());
            }
            let head = label("TU ROSTRO", Some("section"));
            head.set_margin_top(6);
            add(head.upcast_ref());
            let text = match (p.enrolled, conf.identity) {
                (true, true) => "Rostro registrado: solo tú cuentas como presente",
                (true, false) => "Reconocimiento apagado: cualquier cara cuenta como presente · tu rostro sigue guardado",
                _ => "Sin rostro registrado: cualquier cara cuenta como presente",
            };
            add(label(text, Some("dim small")).upcast_ref());
            if p.enrolled {
                let t = if conf.identity { "Apagar reconocimiento" } else { "Encender reconocimiento" };
                let tip = "Sigue vigilando; solo deja de comprobar que eres tú (no borra tu rostro)";
                let b = cmd_button("chip", t, &cmd, Cmd::PresenceIdentity(!conf.identity));
                b.set_tooltip_text(Some(tip));
                add(b.upcast_ref());
            }
            let line = gtk::Box::new(Orientation::Horizontal, 4);
            if p.enrolling {
                line.pack_start(&label("Mirando…", Some("dim small")), false, false, 0);
            } else {
                let t = if p.enrolled { "Añadir muestra" } else { "Registrar mi rostro" };
                line.pack_start(&cmd_button("chip", t, &cmd, Cmd::PresenceEnroll), false, false, 0);
                if p.enrolled {
                    let key = "clear".to_string();
                    let b = if pending.as_deref() == Some("clear") {
                        button("chip danger", Some("¿Seguro?"), Some("Borra tu rostro guardado"))
                    } else {
                        button("chip", Some("Borrar rostro"), Some("Borra tu rostro guardado"))
                    };
                    let (cmd, confirm) = (cmd.clone(), confirm.clone());
                    b.connect_clicked(move |_| {
                        if confirm.ask(&key, 8) {
                            send(&cmd, Cmd::PresenceClear);
                        }
                    });
                    line.pack_start(&b, false, false, 0);
                }
            }
            add(line.upcast_ref());
            if let Some(r) = &p.result {
                add(label(r, Some("dim small")).upcast_ref());
            }
            add(label("El reconocimiento corre en un proceso aparte; la foto nunca se guarda.", Some("dim small")).upcast_ref());
        });
    }
}

/// Avisos del escritorio y de la isla.
pub fn notifs(cmd: &OnCmd) -> Vec<(&'static str, Box<dyn View>)> {
    vec![("notifs", Box::new(NotifsView::new(cmd)))]
}

struct NotifsView {
    frame: Frame,
    cmd: OnCmd,
    list: List<(Vec<crate::pages::data::NotifRow>, bool)>,
}

impl NotifsView {
    fn new(cmd: &OnCmd) -> Self {
        let clear = cmd_button("chip danger", "Borrar", cmd, Cmd::NotifsClear);
        let frame = Frame::new(cmd, "Notificaciones", "home", Some(clear.upcast_ref()));
        let list = List::new(2);
        frame.add(&scroller(&list.area, 330));
        let foot = gtk::Box::new(Orientation::Horizontal, 6);
        foot.set_halign(gtk::Align::End);
        foot.pack_start(&cmd_button("chip", "No molestar", cmd, Cmd::Quick("dnd")), false, false, 0);
        frame.add(&foot);
        Self { frame, cmd: cmd.clone(), list }
    }
}

impl View for NotifsView {
    frame!();

    fn enter(&self) {
        send(&self.cmd, Cmd::NotifsSeen);
    }

    fn render(&self, c: &LiveCtx) {
        let (cmd, now) = (self.cmd.clone(), c.now);
        self.list.fill((c.notifs.clone(), c.clock24), |(rows, h24), add| {
            for (i, n) in rows.iter().enumerate() {
                let title = if n.summary.is_empty() { &n.app } else { &n.summary };
                let mut sub = format!("{} · {}", n.app, ago(n.time, now, *h24));
                if !n.body.is_empty() {
                    sub.push_str(&format!(" — {}", n.body.replace('\n', " ")));
                }
                let rm = icon_button("window-close-symbolic", "Quitar", &cmd, Cmd::NotifRemove(i));
                let c2 = cmd.clone();
                let click = Box::new(move || send(&c2, Cmd::NotifOpen(i))) as Box<dyn Fn()>;
                let w = row(&n.icon, title, &sub, None, Some(click), Some(rm.upcast_ref()));
                if let Some(p) = &n.image {
                    with_thumb(&w, p);
                }
                add(w.upcast_ref());
            }
            if rows.is_empty() {
                add(&empty("No hay notificaciones"));
            }
        });
    }
}

/// Grabación en marcha (wf-recorder): tiempo y botón para detener.
pub fn record(cmd: &OnCmd) -> Vec<(&'static str, Box<dyn View>)> {
    vec![("record", Box::new(RecordView::new(cmd)))]
}

struct RecordView {
    frame: Frame,
    time: Label,
    stop: gtk::Button,
}

impl RecordView {
    fn new(cmd: &OnCmd) -> Self {
        let frame = Frame::new(cmd, "Grabación", "home", None);
        let time = label("", Some("big"));
        time.set_xalign(0.5);
        frame.add(&time);
        let stop = cmd_button("chip danger", "Detener y guardar", cmd, Cmd::Record(false));
        stop.set_halign(gtk::Align::Center);
        frame.add(&stop);
        Self { frame, time, stop }
    }
}

impl View for RecordView {
    frame!();

    fn render(&self, c: &LiveCtx) {
        match c.record_since {
            Some(t) => {
                let s = (c.now - t).max(0.0) as u64;
                self.time.set_text(&format!("● Grabando · {:02}:{:02}", s / 60, s % 60));
                self.stop.set_visible(true);
            }
            None => {
                self.time.set_text("Sin grabación en curso");
                self.stop.set_visible(false);
            }
        }
    }
}
