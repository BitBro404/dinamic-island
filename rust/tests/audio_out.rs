//! Salidas de audio a partir de la salida de `pactl list sinks`.

use isla_dinamica::services::audio_out::parse;

fn sink(name: &str, desc: &str, ports: &[&str], active: &str) -> String {
    let mut s = format!("Sink #1\n\tState: IDLE\n\tName: {name}\n\tDescription: {desc}\n\tMute: no\n\tProperties:\n\t\tdevice.description = \"x\"\n");
    if !ports.is_empty() {
        s += &format!("\tPorts:\n{}\tActive Port: {active}\n", ports.iter().map(|p| format!("\t\t{p}\n")).collect::<String>());
    }
    s + "\tFormats:\n\t\tpcm\n\n"
}

const SPK: &str = "analog-output-speaker: Altavoces (type: Speaker, priority: 10000, availability group: Legacy 3, availability unknown)";

fn jack(state: &str) -> String {
    format!("analog-output-headphones: Auriculares (type: Headphones, priority: 9900, availability group: Legacy 2, {state})")
}

#[test]
fn puertos_de_una_misma_tarjeta() {
    let card = |state: &str| sink("alsa_output.pci", "Audio Interno Estéreo", &[SPK, &jack(state)], "analog-output-speaker");
    let one = parse(&card("not available"), "alsa_output.pci");
    assert_eq!(one.len(), 1, "sin conectar no se ofrece");
    assert!(one[0].active && one[0].port.is_none() && one[0].name == "Altavoces");
    let two = parse(&card("available"), "alsa_output.pci");
    let seen: Vec<_> = two.iter().map(|o| (o.name.as_str(), o.port.as_deref(), o.active, o.icon)).collect();
    assert_eq!(
        seen,
        [
            ("Altavoces", Some("analog-output-speaker"), true, "audio-speakers-symbolic"),
            ("Auriculares", Some("analog-output-headphones"), false, "audio-headphones-symbolic"),
        ]
    );
}

#[test]
fn bluetooth_virtuales_y_nombres_repetidos() {
    let text = [
        sink("alsa_output.pci", "Interno", &[SPK], "analog-output-speaker"),
        sink("bluez_output.AA", "Audífonos de Ñ (2)", &["headset-output: Headset (type: Headset, priority: 0, available)"], "headset-output"),
        sink("alsa_output.pci-2", "Otra", &[SPK], "analog-output-speaker"),
        sink("virtual", "Mezcla", &[], ""),
        sink("alsa_output.hdmi", "HDMI", &["hdmi-output-0: HDMI / DisplayPort (type: HDMI, priority: 5900, not available)"], "hdmi-output-0"),
    ]
    .concat();
    let names: Vec<_> = parse(&text, "bluez_output.AA").into_iter().map(|o| (o.name, o.active)).collect();
    let want = [("Altavoces · Interno", false), ("Audífonos de Ñ (2)", true), ("Altavoces · Otra", false), ("Mezcla", false)];
    assert_eq!(names, want.map(|(n, a)| (n.to_string(), a)));
    assert!(parse("", "x").is_empty() && parse("Sink #4\nbasura", "x").is_empty());
    // PulseAudio antiguo no dice el tipo
    let old = sink("s", "Tarjeta", &["a: Salida (priority: 10, available)"], "a");
    assert_eq!(parse(&old, "s")[0].name, "Salida");
}
