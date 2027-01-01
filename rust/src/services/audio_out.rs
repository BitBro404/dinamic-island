//! Salidas de audio: cuáles hay y cambiar de una a otra con `pactl`.

use crate::services::exec;

/// Un sitio por el que puede sonar: una tarjeta o uno de sus puertos.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Output {
    pub sink: String,
    pub port: Option<String>,
    pub name: String,
    pub icon: &'static str,
    pub active: bool,
}

struct Port {
    id: String,
    name: String,
    kind: String,
}

/// `    id: Nombre (type: Speaker, priority: 100, not available)`; `None` si no está conectado.
fn port(line: &str) -> Option<Port> {
    let (id, rest) = line.trim().split_once(": ")?;
    let at = rest.rfind(" (type: ").or_else(|| rest.rfind(" (priority: "))?;
    let (name, info) = (&rest[..at], &rest[at + 2..]);
    let kind = info.strip_prefix("type: ").and_then(|t| t.split(',').next()).unwrap_or_default();
    (!info.contains("not available")).then(|| Port { id: id.into(), name: name.into(), kind: kind.into() })
}

fn icon(sink: &str, kind: &str) -> &'static str {
    match kind {
        "Headphones" | "Headset" | "Earpiece" => "audio-headphones-symbolic",
        "HDMI" | "TV" => "video-display-symbolic",
        _ if sink.starts_with("bluez") => "audio-headphones-symbolic",
        _ => "audio-speakers-symbolic",
    }
}

/// Lee `pactl list sinks` en texto: su JSON pierde los nombres con tildes.
pub fn parse(text: &str, default: &str) -> Vec<Output> {
    let mut out: Vec<(Output, String)> = Vec::new();
    for block in text.split("Sink #").skip(1) {
        let field = |key: &str| block.lines().find_map(|l| l.strip_prefix('\t')?.strip_prefix(key)).map(str::trim);
        let Some(sink) = field("Name: ") else { continue };
        let desc = field("Description: ").filter(|d| *d != "(null)").unwrap_or(sink);
        let listed: Vec<&str> = block
            .lines()
            .skip_while(|l| *l != "\tPorts:")
            .skip(1)
            .take_while(|l| l.starts_with("\t\t"))
            .collect();
        let ports: Vec<Port> = listed.iter().filter_map(|l| port(l)).collect();
        let base = |kind: &str| Output {
            sink: sink.into(),
            icon: icon(sink, kind),
            active: sink == default,
            ..Default::default()
        };
        if listed.is_empty() {
            out.push((Output { name: desc.into(), ..base("") }, desc.into()));
        }
        // en un aparato externo dice más su nombre que el del puerto
        let external = sink.starts_with("bluez") || sink.contains(".usb-");
        let several = ports.len() > 1;
        for p in ports {
            let name = if external && !several { desc.to_string() } else { p.name };
            let active = sink == default && (!several || field("Active Port: ") == Some(&p.id));
            let o = Output { port: several.then_some(p.id), name, active, ..base(&p.kind) };
            out.push((o, desc.into()));
        }
    }
    let names: Vec<String> = out.iter().map(|(o, _)| o.name.clone()).collect();
    out.into_iter()
        .map(|(mut o, desc)| {
            if o.name != desc && names.iter().filter(|n| **n == o.name).count() > 1 {
                o.name = format!("{} · {desc}", o.name);
            }
            o
        })
        .collect()
}

fn pactl(args: &[&str]) -> Option<String> {
    let out = exec::output("pactl", args, &[("LC_ALL", "C")]).ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Cambia la salida y lleva a ella lo que ya suena.
pub fn set(o: &Output) -> bool {
    if let Some(port) = &o.port {
        if pactl(&["set-sink-port", &o.sink, port]).is_none() {
            return false;
        }
    }
    if pactl(&["set-default-sink", &o.sink]).is_none() {
        return false;
    }
    for line in pactl(&["list", "short", "sink-inputs"]).unwrap_or_default().lines() {
        // alguna app puede haberse cerrado ya o no dejarse mover
        if let Some(id) = line.split('\t').next() {
            let _ = pactl(&["move-sink-input", id, &o.sink]);
        }
    }
    true
}
