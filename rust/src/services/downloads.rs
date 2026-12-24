//! Descargas en curso (Chrome: *.crdownload, Firefox: *.part) y terminadas. Espejo de `services/downloads.py`.

use crate::pages::data::{DownloadRow, DownloadsInfo};
use std::path::Path;
use std::time::UNIX_EPOCH;

const PARTIAL: [&str; 2] = [".crdownload", ".part"];
/// Un parcial que no cambia en este tiempo está detenido o abandonado.
const STALL: f64 = 60.0;

/// Archivos visibles de la carpeta; `None` si no se puede leer.
pub fn list(dir: &Path) -> Option<Vec<DownloadRow>> {
    let rows = std::fs::read_dir(dir).ok()?.flatten().filter_map(|e| {
        let meta = e.metadata().ok().filter(|m| m.is_file())?;
        let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(DownloadRow {
            name: e.file_name().to_string_lossy().into(),
            path: e.path().to_string_lossy().into(),
            size: meta.len(),
            mtime: mtime.as_secs_f64(),
            ..Default::default()
        })
    });
    Some(rows.filter(|r| !r.name.starts_with('.')).collect())
}

/// Reparte los archivos en activas, detenidas y recientes, y dice qué terminó o se canceló desde `old`.
/// `dt`: segundos desde la lectura anterior.
pub fn update(
    old: &DownloadsInfo,
    files: Vec<DownloadRow>,
    now: f64,
    dt: f64,
) -> (DownloadsInfo, Vec<(&'static str, DownloadRow)>) {
    let mut new = DownloadsInfo {
        dir: old.dir.clone(),
        ..Default::default()
    };
    for mut f in files {
        let Some(name) = PARTIAL.iter().find_map(|s| f.name.strip_suffix(s)) else {
            new.recent.push(f);
            continue;
        };
        f.name = name.into();
        if now - f.mtime > STALL {
            f.stalled = true;
            new.stalled.push(f);
            continue;
        }
        f.started = now;
        if let Some(prev) = old.active.iter().find(|p| p.path == f.path) {
            let speed = f.size.saturating_sub(prev.size) as f64 / dt.max(0.2);
            f.speed = speed * 0.6 + prev.speed * 0.4;
            f.started = prev.started;
        }
        new.active.push(f);
    }
    new.active.sort_by(|a, b| b.started.total_cmp(&a.started));
    new.recent.sort_by(|a, b| b.mtime.total_cmp(&a.mtime));
    let here = |p: &DownloadRow| {
        let same = |r: &DownloadRow| r.path == p.path;
        new.active.iter().any(same) || new.stalled.iter().any(same)
    };
    // Chrome no sabe el nombre final hasta que se confirma la descarga
    let unnamed = |n: &str| n.starts_with("Sin confirmar") || n.starts_with("Unconfirmed");
    let events = old
        .active
        .iter()
        .filter(|p| !here(p))
        .map(|p| {
            let done = new
                .recent
                .iter()
                .find(|f| now - f.mtime < 120.0 && (f.name == p.name || unnamed(&p.name)));
            match done {
                Some(f) => ("done", f.clone()),
                None => ("cancelled", p.clone()),
            }
        })
        .collect();
    new.recent.truncate(8);
    (new, events)
}
