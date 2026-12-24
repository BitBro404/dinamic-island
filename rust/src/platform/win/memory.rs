//! Memoria: cuánta queda y devolver al sistema la que no usan tus programas en reposo.

use super::system::{process_path, processes, Proc};
use crate::services::memrelief::{Apps, Mem};
use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::{Owned, BOOL, PCWSTR};
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

const PAGE: u64 = 4096;

/// Suma (tamaño, en uso), en páginas, de cada archivo de paginación.
unsafe extern "system" fn add_page_file(sum: *mut c_void, info: *mut ENUM_PAGE_FILE_INFORMATION, _: PCWSTR) -> BOOL {
    let sum = &mut *sum.cast::<(u64, u64)>();
    sum.0 += (*info).TotalSize as u64;
    sum.1 += (*info).TotalInUse as u64;
    true.into()
}

pub fn mem() -> Option<Mem> {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let mut files = (0u64, 0u64);
    unsafe {
        GlobalMemoryStatusEx(&mut m).ok()?;
        EnumPageFilesW(Some(add_page_file), (&raw mut files).cast()).ok()?;
    }
    Some(Mem {
        total: m.ullTotalPhys,
        avail: m.ullAvailPhys,
        swap_total: files.0 * PAGE,
        swap_free: files.0.saturating_sub(files.1) * PAGE,
    })
}

/// Tus programas en segundo plano. Sin los de Windows, la isla ni el que tienes delante.
fn background() -> Vec<Proc> {
    let all = processes().unwrap_or_default();
    let mut front = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut front)) };
    let me = std::process::id();
    let mine = all.iter().find(|p| p.pid == me).map(|p| p.session);
    let busy: Vec<String> = all.iter().filter(|p| p.pid == me || p.pid == front).map(|p| p.name.clone()).collect();
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase() + "\\";
    all.into_iter()
        .filter(|p| Some(p.session) == mine && !busy.contains(&p.name))
        .filter(|p| process_path(p.pid).is_some_and(|path| !path.to_lowercase().starts_with(&system)))
        .collect()
}

/// Programa → (memoria propia, µs de CPU).
pub fn apps() -> Apps {
    let mut out = Apps::new();
    for p in background() {
        let a = out.entry(p.name).or_default();
        *a = (a.0 + p.own_ram, a.1 + p.cpu / 10);
    }
    out
}

/// Devuelve al sistema la memoria de un programa: Windows la guarda y la recupera si vuelve a usarla.
pub fn trim(name: &str) {
    for p in background().iter().filter(|p| p.name == name) {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA, false, p.pid) {
                let _ = EmptyWorkingSet(*Owned::new(h));
            }
        }
    }
}

/// Memoria propia de cada programa.
pub fn by_name() -> HashMap<String, u64> {
    let mut out = HashMap::new();
    for p in processes().unwrap_or_default() {
        *out.entry(p.name).or_default() += p.own_ram;
    }
    out
}
