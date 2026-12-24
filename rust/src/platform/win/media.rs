//! Lo que suena, con los controles multimedia del sistema (los de la pantalla de bloqueo).

use super::wait;
use crate::services::media::{pick, MediaNow};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Foundation::IAsyncOperation;
use windows::Storage::Streams::{Buffer, DataReader, IRandomAccessStreamWithContentType, InputStreamOptions};
use windows::core::Result;

const LIMIT_MS: u64 = 1000;

fn sessions() -> Result<Vec<Session>> {
    static MANAGER: std::sync::OnceLock<Manager> = std::sync::OnceLock::new();
    let manager = match MANAGER.get() {
        Some(m) => m,
        None => {
            let m = wait(&Manager::RequestAsync()?, LIMIT_MS)?;
            MANAGER.get_or_init(|| m)
        }
    };
    Ok(manager.GetSessions()?.into_iter().collect())
}

fn find(name: &str) -> Result<Option<Session>> {
    Ok(sessions()?.into_iter().find(|s| s.SourceAppUserModelId().is_ok_and(|id| id == *name)))
}

fn read(s: &Session) -> Result<Option<MediaNow>> {
    let status = s.GetPlaybackInfo()?.PlaybackStatus()?;
    if !matches!(status, Status::Playing | Status::Paused) {
        return Ok(None);
    }
    let p = wait(&s.TryGetMediaPropertiesAsync()?, LIMIT_MS)?;
    let title = p.Title()?.to_string_lossy();
    if title.is_empty() {
        return Ok(None);
    }
    let (artist, album) = (p.Artist()?.to_string_lossy(), p.AlbumTitle()?.to_string_lossy());
    let time = s.GetTimelineProperties()?;
    let playing = status == Status::Playing;
    let art = if p.Thumbnail().is_ok() { format!("smtc:{title}|{artist}|{album}") } else { String::new() };
    let length = time.EndTime()?.duration as f64 / 1e7;
    let updated = time.LastUpdatedTime()?.universal_time as f64 / 1e7 - 11_644_473_600.0;
    let since = crate::services::runtime::epoch() - updated;
    let position = position(time.Position()?.duration as f64 / 1e7, length, playing.then_some(since));
    Ok(Some(MediaNow { name: s.SourceAppUserModelId()?.to_string_lossy(), title, artist, album, art, length, position, playing }))
}

/// Las apps publican la posición de vez en cuando: si suena, se suma el tiempo pasado desde entonces.
pub fn position(at: f64, length: f64, since: Option<f64>) -> f64 {
    let now = at + since.filter(|s| (0.0..=length).contains(s)).unwrap_or(0.0);
    now.clamp(0.0, length.max(at).max(0.0))
}

/// Bloquea: llamar desde un hilo.
pub fn poll(last: Option<&str>) -> Option<MediaNow> {
    pick(sessions().ok()?.iter().filter_map(|s| read(s).ok().flatten()).collect(), last)
}

pub fn command(name: &str, method: &str) -> Result<()> {
    let Some(s) = find(name)? else { return Ok(()) };
    let done = match method {
        "Next" => s.TrySkipNextAsync()?,
        "Previous" => s.TrySkipPreviousAsync()?,
        _ => s.TryTogglePlayPauseAsync()?,
    };
    wait(&done, LIMIT_MS).map(|_| ())
}

/// Imagen de lo que suena en esa app.
pub fn art(name: &str) -> Result<Vec<u8>> {
    // la carátula suele llegar un momento después que el título
    std::thread::sleep(std::time::Duration::from_millis(500));
    let Some(s) = find(name)? else { return Ok(Vec::new()) };
    let p = wait(&s.TryGetMediaPropertiesAsync()?, LIMIT_MS)?;
    bytes(&p.Thumbnail()?.OpenReadAsync()?)
}

/// Contenido de una imagen que entrega el sistema.
pub(super) fn bytes(opening: &IAsyncOperation<IRandomAccessStreamWithContentType>) -> Result<Vec<u8>> {
    const MAX: u64 = 10 << 20;
    let stream = wait(opening, LIMIT_MS)?;
    let size = stream.Size()?.min(MAX) as u32;
    let read = stream.ReadAsync(&Buffer::Create(size)?, size, InputStreamOptions::None)?.join()?;
    let mut bytes = vec![0; read.Length()? as usize];
    DataReader::FromBuffer(&read)?.ReadBytes(&mut bytes)?;
    Ok(bytes)
}
