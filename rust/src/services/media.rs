//! Música (MPRIS): qué suena, su carátula y las órdenes al reproductor. Espejo de `services/media.py`.

use crate::ui::skins::Rgb;
use gtk::gdk_pixbuf::{InterpType, Pixbuf, PixbufLoader};
use gtk::gio::{self, DBusCallFlags, DBusConnection};
use gtk::glib::{ToVariant, Variant, VariantTy};
use gtk::prelude::PixbufLoaderExt;
use std::collections::HashMap;

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const IFACE: &str = "org.mpris.MediaPlayer2.Player";
const BUS: &str = "org.freedesktop.DBus";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MediaNow {
    /// Nombre del reproductor en el bus.
    pub name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art: String,
    pub length: f64,
    pub position: f64,
    pub playing: bool,
}

type Props = HashMap<String, Variant>;

fn text(p: &Props, key: &str) -> String {
    p.get(key).and_then(|v| v.get()).unwrap_or_default()
}

/// Microsegundos → segundos; cada reproductor usa el tipo de número que quiere.
fn secs(p: &Props, key: &str) -> f64 {
    let us = p.get(key).map_or(0.0, |v| {
        v.get::<i64>()
            .map(|n| n as f64)
            .or_else(|| v.get::<u64>().map(|n| n as f64))
            .or_else(|| v.get::<f64>())
            .unwrap_or(0.0)
    });
    us.max(0.0) / 1e6
}

/// Lo que publica un reproductor; `None` si está parado o no dice qué suena.
pub fn parse_player(name: &str, p: &Props) -> Option<MediaNow> {
    let meta: Props = p.get("Metadata").and_then(|v| v.get()).unwrap_or_default();
    let title = text(&meta, "xesam:title");
    let status = text(p, "PlaybackStatus");
    if title.is_empty() || !matches!(status.as_str(), "Playing" | "Paused") {
        return None;
    }
    let artist = meta
        .get("xesam:artist")
        .and_then(|v| v.get::<Vec<String>>().or_else(|| Some(vec![v.get()?])))
        .unwrap_or_default();
    Some(MediaNow {
        name: name.into(),
        title,
        artist: artist
            .into_iter()
            .filter(|a| !a.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        album: text(&meta, "xesam:album"),
        art: text(&meta, "mpris:artUrl"),
        length: secs(&meta, "mpris:length"),
        position: secs(p, "Position"),
        playing: status == "Playing",
    })
}

/// El que suena (mejor el último que se usó); si todos están en pausa, el último usado.
pub fn pick(found: Vec<MediaNow>, last: Option<&str>) -> Option<MediaNow> {
    let any = found.iter().any(|m| m.playing);
    let mut usable: Vec<_> = found.into_iter().filter(|m| m.playing == any).collect();
    let i = usable.iter().position(|m| Some(m.name.as_str()) == last);
    (!usable.is_empty()).then(|| usable.swap_remove(i.unwrap_or(0)))
}

pub async fn poll(bus: &DBusConnection, last: Option<String>) -> Option<MediaNow> {
    let call = |dest: String, path, iface, method, args: Option<Variant>, reply: &'static str| {
        bus.call_future(
            Some(&dest),
            path,
            iface,
            method,
            args.as_ref(),
            VariantTy::new(reply).ok(),
            DBusCallFlags::NONE,
            300,
        )
    };
    let names = call(BUS.into(), "/org/freedesktop/DBus", BUS, "ListNames", None, "(as)")
        .await
        .ok()?;
    let mut found = Vec::new();
    for name in names.child_value(0).get::<Vec<String>>()? {
        if !name.starts_with(PREFIX) {
            continue;
        }
        let args = Some((IFACE,).to_variant());
        let props = "org.freedesktop.DBus.Properties";
        if let Ok(v) = call(name.clone(), PATH, props, "GetAll", args, "(a{sv})").await {
            let p: Props = v.child_value(0).get().unwrap_or_default();
            found.extend(parse_player(&name, &p));
        }
    }
    pick(found, last.as_deref())
}

pub fn command(bus: &DBusConnection, name: &str, method: &str) {
    bus.call(
        Some(name),
        PATH,
        IFACE,
        method,
        None,
        None,
        DBusCallFlags::NONE,
        1000,
        None::<&gio::Cancellable>,
        |_| {},
    );
}

/// Lado máximo que se guarda de una carátula: sobra para 44 px en pantallas densas.
const ART_MAX: i32 = 176;

/// Carátula cuadrada y pequeña a partir del archivo; `None` si no es una imagen.
pub fn decode_art(bytes: &[u8]) -> Option<Pixbuf> {
    let loader = PixbufLoader::new();
    let ok = loader.write(bytes).is_ok();
    let pb = (loader.close().is_ok() && ok).then(|| loader.pixbuf())??;
    let side = pb.width().min(pb.height());
    let (x, y) = ((pb.width() - side) / 2, (pb.height() - side) / 2);
    let px = side.min(ART_MAX);
    pb.new_subpixbuf(x, y, side, side)
        .scale_simple(px, px, InterpType::Bilinear)
}

pub const GREEN: Rgb = (0.19, 0.82, 0.35);

fn rgb_to_hsv(r: f64, g: f64, b: f64) -> Rgb {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    if d == 0.0 {
        return (0.0, 0.0, max);
    }
    let h = if max == r {
        (g - b) / d
    } else if max == g {
        2.0 + (b - r) / d
    } else {
        4.0 + (r - g) / d
    };
    ((h / 6.0).rem_euclid(1.0), d / max, max)
}

fn hsv_to_rgb(h: f64, s: f64, v: f64) -> Rgb {
    let f = |n: f64| {
        let k = (n + h * 6.0) % 6.0;
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    (f(5.0), f(3.0), f(1.0))
}

/// Color llamativo de una carátula (barras y brillo), legible sobre negro.
pub fn vivid_color(pb: Option<&Pixbuf>) -> Rgb {
    let Some(small) = pb.and_then(|p| p.scale_simple(12, 12, InterpType::Bilinear)) else {
        return GREEN;
    };
    let (n, stride) = (small.n_channels() as usize, small.rowstride() as usize);
    let bytes = small.read_pixel_bytes();
    // por tono: peso, y tono, saturación y brillo ponderados
    let mut buckets = [[0.0_f64; 4]; 12];
    for i in (0..12).flat_map(|y| (0..12).map(move |x| y * stride + x * n)) {
        let c = |k: usize| bytes[i + k] as f64 / 255.0;
        let (h, s, v) = rgb_to_hsv(c(0), c(1), c(2));
        if v >= 0.15 {
            let w = s * v;
            let b = &mut buckets[((h * 12.0) as usize).min(11)];
            for (acc, x) in b.iter_mut().zip([1.0, h, s, v]) {
                *acc += x * w;
            }
        }
    }
    let [w, h, s, v] = buckets
        .into_iter()
        .max_by(|a, b| a[0].total_cmp(&b[0]))
        .unwrap_or_default();
    if w <= 0.0 || s / w < 0.18 {
        return GREEN;
    }
    hsv_to_rgb(h / w, (s / w).clamp(0.5, 0.85), (v / w).max(0.88))
}
