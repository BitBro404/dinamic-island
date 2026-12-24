//! Adaptadores al escritorio: detección, cadenas de métodos e informe `--doctor`.

pub mod appearance;
pub mod apps;
pub mod audio;
pub mod capture;
pub mod chain;
pub mod clipboard;
pub mod dbus;
pub mod desktop;
pub mod dnd;
pub mod doctor;
pub mod idle;
pub mod lock;
pub mod notify;
pub mod placement;
pub mod record;
pub mod screen;
pub mod session_actions;
pub mod session_env;
pub mod shell;
pub mod spec;
pub mod terminal;
#[cfg(windows)]
pub mod win;

/// Funciones que este sistema aún no tiene: ni se ofrecen ni se sondean. Se vacía al portarlas.
#[cfg(windows)]
pub const UNPORTED: &[&str] = &[
    "mem_relief", "units",
];
#[cfg(not(windows))]
pub const UNPORTED: &[&str] = &[];

pub fn ported(key: &str) -> bool {
    !UNPORTED.contains(&key)
}

/// Dueño de un archivo o proceso de `/proc`; `None` si no se puede saber.
pub fn owner(path: &std::path::Path) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).ok().map(|m| m.uid())
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}
