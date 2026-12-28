//! Grabación de pantalla: mismos argv y misma cadena que el original.

use crate::platform::chain::Method;
use crate::platform::shell;
use crate::platform::spec::Act;

pub const PORTAL_BUS: &str = "org.freedesktop.portal.Desktop";
pub const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";

pub fn geometry(geom: &str) -> (String, String) {
    let (pos, size) = geom.split_once(' ').expect("geometría «x,y WxH»");
    let (x, y) = pos.split_once(',').expect("posición x,y");
    (format!(":0+{x}+{y}"), size.to_string())
}

pub fn to_ffmpeg(geom: &str, display: &str) -> (String, String) {
    let (pos, size) = geom.split_once(' ').expect("geometría «x,y WxH»");
    (format!("{display}+{pos}"), size.to_string())
}

pub fn audio_argv(device: Option<&str>) -> Vec<String> {
    match device {
        Some(d) if !d.is_empty() => vec!["-f".into(), "pulse".into(), "-i".into(), d.into()],
        _ => Vec::new(),
    }
}

pub fn wf_argv(geom: &str, path: &str, audio: Option<&str>) -> Vec<String> {
    let mut argv: Vec<String> = [
        "wf-recorder",
        "-y",
        "-g",
        geom,
        "-f",
        path,
        "-c",
        "libx264",
        "-p",
        "preset=veryfast",
        "-p",
        "crf=23",
        "-x",
        "yuv420p",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    if let Some(d) = audio.filter(|d| !d.is_empty()) {
        argv.push(format!("--audio={d}"));
    }
    argv
}

pub fn ffmpeg_argv(
    geom: Option<&str>,
    path: &str,
    audio: Option<&str>,
    display: &str,
) -> Vec<String> {
    let mut argv: Vec<String> = ["ffmpeg", "-y", "-f", "x11grab"]
        .into_iter()
        .map(String::from)
        .collect();
    match geom {
        Some(g) => {
            let (input, size) = to_ffmpeg(g, display);
            argv.extend([
                "-video_size".into(),
                size,
                "-framerate".into(),
                "30".into(),
                "-i".into(),
                input,
            ]);
        }
        None => argv.extend([
            "-framerate".into(),
            "30".into(),
            "-i".into(),
            display.into(),
        ]),
    }
    argv.extend(audio_argv(audio));
    argv.extend(
        [
            "-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-pix_fmt", "yuv420p",
        ]
        .into_iter()
        .map(String::from),
    );
    if audio.is_some() {
        argv.extend(["-c:a".into(), "aac".into()]);
    }
    argv.push(path.into());
    argv
}

pub fn methods() -> Vec<Method> {
    vec![
        Method::with_spec(
            "wf-recorder",
            |t, d| d.wlr && t.has(&["wf-recorder"]),
            "wf-recorder",
            Act::Process(&["wf-recorder"]),
        ),
        Method::with_spec(
            "spectacle",
            |t, _| t.has(&["spectacle"]),
            "spectacle",
            Act::None,
        ),
        Method::with_spec(
            "ffmpeg (X11)",
            |t, d| t.has(&["ffmpeg"]) && (d.x11 || d.xwayland),
            "ffmpeg",
            Act::Process(&["ffmpeg"]),
        ),
        Method::with_spec(shell::LABEL, |t, _| t.has_name(shell::BUS), "", Act::None),
        Method::with_spec("portal", |_, _| true, "xdg-desktop-portal", Act::None),
    ]
}

pub fn names() -> Vec<&'static str> {
    methods().into_iter().map(|m| m.name).collect()
}
