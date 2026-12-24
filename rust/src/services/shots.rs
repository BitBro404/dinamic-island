//! Capturas y grabación de pantalla (`capture.py`). grim + slurp en compositores wlroots;
//! Spectacle en KDE (allí no existe el protocolo de captura de wlroots).
#![cfg_attr(windows, allow(dead_code, unused_imports))] // lo usa la parte de Linux

use crate::platform::chain::Tools;
use crate::platform::desktop::Desktop;
use crate::services::exec;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Grim,
    Spectacle,
}

/// Herramienta según el escritorio: grim solo donde hay wlroots (en KWin falla).
pub fn tool_for(wlr: bool, has: impl Fn(&str) -> bool) -> Option<Tool> {
    if wlr && has("grim") && has("slurp") {
        Some(Tool::Grim)
    } else if has("spectacle") {
        Some(Tool::Spectacle)
    } else {
        None
    }
}

pub fn tool() -> Option<Tool> {
    let tools = Tools::real();
    tool_for(Desktop::real().wlr, |t| tools.has(&[t]))
}

/// argv de una captura: `geom` (x,y WxH) para una pantalla con grim; None = elegir área.
pub fn shot_argv(tool: Tool, geom: Option<&str>, path: &str) -> Vec<String> {
    let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    match (tool, geom) {
        (Tool::Grim, Some(g)) => v(&["grim", "-g", g, path]),
        (Tool::Grim, None) => v(&["grim", path]), // sin área: el área llega de slurp antes
        (Tool::Spectacle, Some(_)) => v(&["spectacle", "-b", "-n", "-m", "-o", path]),
        (Tool::Spectacle, None) => v(&["spectacle", "-b", "-n", "-r", "-o", path]),
    }
}

fn folder(kind: gtk::glib::UserDirectory, fallback: &str, sub: &str) -> PathBuf {
    let base = gtk::glib::user_special_dir(kind).unwrap_or_else(|| gtk::glib::home_dir().join(fallback));
    let dir = base.join(sub);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn stamp(prefix: &str, ext: &str) -> String {
    let now = gtk::glib::DateTime::now_local().ok().and_then(|d| d.format("%Y-%m-%d %H-%M-%S").ok());
    format!("{prefix} {}.{ext}", now.map(|s| s.to_string()).unwrap_or_default())
}

/// Área elegida con slurp («x,y WxH»), o None si se canceló.
fn slurp() -> Option<String> {
    let o = exec::output("slurp", &["-d", "-b", "00000099", "-c", "ffffffff", "-s", "00000000", "-w", "2"], &[]).ok()?;
    let g = String::from_utf8_lossy(&o.stdout).trim().to_string();
    (o.status.success() && !g.is_empty()).then_some(g)
}

/// Toma una captura (bloquea: llamarla en otro hilo). `monitor` = geometría de esa pantalla.
#[cfg(windows)]
pub fn take(monitor: Option<String>) -> Result<PathBuf, String> {
    let Some(geom) = monitor else {
        snip("ms-screenclip:")?;
        return Err(String::new()); // Recortes guarda, copia y avisa por su cuenta
    };
    let path = folder(gtk::glib::UserDirectory::Pictures, "Imágenes", "Capturas").join(stamp("Captura", "png"));
    let shot = crate::platform::win::screen::grab(&geom).ok_or("No se pudo capturar")?;
    shot.savev(&path, "png", &[]).map_err(|_| "No se pudo guardar la captura")?;
    Ok(path)
}

/// Abre la herramienta Recortes y espera a que congele la pantalla, sin la isla en medio.
#[cfg(windows)]
fn snip(uri: &str) -> Result<(), String> {
    if !crate::platform::win::open(uri) {
        return Err("No se pudo abrir la herramienta Recortes".into());
    }
    std::thread::sleep(std::time::Duration::from_millis(1500));
    Ok(())
}

#[cfg(not(windows))]
pub fn take(monitor: Option<String>) -> Result<PathBuf, String> {
    let tool = tool().ok_or("No hay herramienta de captura (instala spectacle, o grim y slurp)")?;
    let path = folder(gtk::glib::UserDirectory::Pictures, "Imágenes", "Capturas").join(stamp("Captura", "png"));
    let p = path.display().to_string();
    let geom = match (tool, monitor) {
        (Tool::Grim, None) => Some(slurp().ok_or("")?),
        (_, m) => m,
    };
    let argv = shot_argv(tool, geom.as_deref(), &p);
    let args: Vec<&str> = argv[1..].iter().map(String::as_str).collect();
    let ok = exec::output(&argv[0], &args, &[]).is_ok_and(|o| o.status.success());
    // Spectacle sale bien aunque canceles la región: lo que vale es que exista el archivo
    if ok && path.exists() {
        // el PNG entra por stdin desde el archivo (es binario)
        if let Ok(f) = std::fs::File::open(&path) {
            let _ = Command::new("wl-copy").args(["-t", "image/png"]).env("PATH", exec::SAFE_PATH).stdin(f).status();
        }
        Ok(path)
    } else if path.exists() || ok {
        Err(String::new()) // cancelada
    } else {
        Err("No se pudo capturar".into())
    }
}

/// Grabación en marcha.
pub enum Recording {
    /// Spectacle o Recortes: graba y se detiene con sus propios controles; guarda en Vídeos y avisa.
    Spectacle,
    Wf(Child, PathBuf),
}

/// Empieza a grabar (bloquea mientras eliges el área).
#[cfg(windows)]
pub fn start_record(_monitor: Option<String>) -> Result<Recording, String> {
    snip("ms-screenclip:?type=recording").map(|()| Recording::Spectacle)
}

#[cfg(not(windows))]
pub fn start_record(monitor: Option<String>) -> Result<Recording, String> {
    match tool().ok_or("No hay herramienta de grabación (instala spectacle, o wf-recorder y slurp)")? {
        Tool::Spectacle => {
            let mode = if monitor.is_some() { "s" } else { "r" };
            Command::new("spectacle")
                .args(["-R", mode])
                .env("PATH", exec::SAFE_PATH)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map(|mut c| {
                    std::thread::spawn(move || c.wait()); // sin zombi
                    Recording::Spectacle
                })
                .map_err(|e| e.to_string())
        }
        Tool::Grim => {
            if !Tools::real().has(&["wf-recorder"]) {
                return Err("Falta wf-recorder".into());
            }
            let geom = match monitor {
                Some(g) => g,
                None => slurp().ok_or("")?,
            };
            let path = folder(gtk::glib::UserDirectory::Videos, "Vídeos", "Grabaciones").join(stamp("Grabación", "mp4"));
            let argv = crate::platform::record::wf_argv(&geom, &path.display().to_string(), None);
            let child = Command::new(&argv[0])
                .args(&argv[1..])
                .env("PATH", exec::SAFE_PATH)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok(Recording::Wf(child, path))
        }
    }
}

/// Detiene wf-recorder (SIGINT: cierra bien el vídeo) y espera a que termine.
pub fn stop_record(mut child: Child) -> bool {
    let pid = child.id().to_string();
    let _ = exec::output("kill", &["-INT", &pid], &[]);
    child.wait().is_ok_and(|s| s.success() || s.code() == Some(255))
}
