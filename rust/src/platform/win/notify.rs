//! Avisos de otras apps. Windows deja leerlos sin empaquetar la isla, pero no le avisa de los nuevos: se consultan.

use super::{media, wait};
use crate::identity::private::{private_dir, write_private};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};
use windows::core::Result;
use windows::Foundation::Size;
use windows::UI::Notifications::Management::{UserNotificationListener as Listener, UserNotificationListenerAccessStatus as Access};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, ToastNotificationManager, ToastNotificationMode, UserNotification};

const LIMIT_MS: u64 = 5000;

pub struct Toast {
    pub app: String,
    /// Identificador con el que Windows abre la app.
    pub id: String,
    pub title: String,
    pub body: String,
    /// Logotipo de la app, en un archivo.
    pub logo: Option<String>,
    /// Con «No molestar» encendido.
    pub quiet: bool,
}

static DENIED: AtomicBool = AtomicBool::new(false);

/// ¿Está prohibido leer avisos en Configuración?
pub fn denied() -> bool {
    DENIED.load(Ordering::Relaxed)
}

/// ¿Está puesto «No molestar»? Windows deja leerlo, no cambiarlo.
pub fn do_not_disturb() -> Option<bool> {
    let mode = ToastNotificationManager::GetDefault().and_then(|m| m.NotificationMode()).ok()?;
    Some(mode != ToastNotificationMode::Unrestricted)
}

/// Llama a `sink`, desde otro hilo, con cada aviso que llegue a partir de ahora.
pub fn listen(sink: impl Fn(Toast) + Send + 'static) {
    std::thread::spawn(move || {
        if let Err(e) = run(sink) {
            eprintln!("avisos: {e}");
        }
    });
}

/// Leer la lista cuesta unos 13 ms de procesador: solo se hace si cambió el archivo donde Windows la guarda.
fn changed_at() -> Option<SystemTime> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    std::fs::metadata(dir.join(r"Microsoft\Windows\Notifications\wpndatabase.db-wal")).ok()?.modified().ok()
}

fn run(sink: impl Fn(Toast)) -> Result<()> {
    let listener = Listener::Current()?;
    let mut seen: Option<HashSet<u32>> = None;
    let mut logos = HashMap::new();
    let mut last: Option<(Option<SystemTime>, Instant)> = None;
    loop {
        let stamp = changed_at();
        // shortcut: ese archivo no está documentado; si deja de servir, los avisos llegan con hasta 10 s de retraso
        if last.is_none_or(|(s, at)| s != stamp || at.elapsed() > Duration::from_secs(10)) {
            last = Some((stamp, Instant::now()));
            let allowed = listener.GetAccessStatus()? == Access::Allowed;
            DENIED.store(!allowed, Ordering::Relaxed);
            if !allowed {
                seen = None;
            } else if let Ok(all) = list(&listener) {
                for (_, n) in fresh(&mut seen, all) {
                    if let Ok(t) = read(&n, &mut logos) {
                        sink(t);
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn list(listener: &Listener) -> Result<Vec<(u32, UserNotification)>> {
    let all = wait(&listener.GetNotificationsAsync(NotificationKinds::Toast)?, LIMIT_MS)?;
    all.into_iter().map(|n| Ok((n.Id()?, n))).collect()
}

/// Los que no estaban en la lectura anterior, del más antiguo al más nuevo. En la primera, ninguno es nuevo.
pub fn fresh<T>(seen: &mut Option<HashSet<u32>>, all: Vec<(u32, T)>) -> Vec<(u32, T)> {
    let old = seen.replace(all.iter().map(|(id, _)| *id).collect());
    let mut new: Vec<_> = all.into_iter().filter(|(id, _)| old.as_ref().is_some_and(|o| !o.contains(id))).collect();
    new.sort_by_key(|(id, _)| *id);
    new
}

fn read(n: &UserNotification, logos: &mut HashMap<String, Option<String>>) -> Result<Toast> {
    let info = n.AppInfo()?;
    let id = info.AppUserModelId()?.to_string_lossy();
    let visual = n.Notification()?.Visual()?;
    let mut texts = Vec::new();
    for t in visual.GetBinding(&KnownNotificationBindings::ToastGeneric()?)?.GetTextElements()? {
        texts.push(t.Text()?.to_string_lossy());
    }
    let title = if texts.is_empty() { String::new() } else { texts.remove(0) };
    let logo = logos.entry(id.clone()).or_insert_with(|| {
        let stream = info.DisplayInfo().ok()?.GetLogo(Size { Width: 48.0, Height: 48.0 }).ok()?.OpenReadAsync().ok()?;
        save_logo(&id, &media::bytes(&stream).ok()?)
    });
    Ok(Toast {
        app: info.DisplayInfo()?.DisplayName()?.to_string_lossy(),
        title,
        body: texts.join("\n"),
        logo: logo.clone(),
        quiet: do_not_disturb() == Some(true),
        id,
    })
}

fn save_logo(id: &str, png: &[u8]) -> Option<String> {
    let dir = gtk::glib::user_data_dir().join(r"isla-dinamica\avisos");
    private_dir(&dir).ok()?;
    let name: String = id.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    let path = dir.join(name).with_extension("png");
    write_private(&path, png).ok()?;
    Some(path.to_string_lossy().into_owned())
}
