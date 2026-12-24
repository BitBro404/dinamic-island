//! Lo que en Linux dan `/proc` y `ss`: cómo se lanzó cada proceso, qué puertos escucha, cerrarlo y traer su ventana.

use super::system::{open_process, snapshot, ticks};
use crate::dev::servers::ProcInfo;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::fmt::Write;
use std::net::{Ipv4Addr, Ipv6Addr};
use windows::core::{Owned, BOOL, HSTRING};
use windows::Win32::Foundation::{LocalFree, HANDLE, HLOCAL, HWND, LPARAM};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::CommandLineToArgvW;
use windows::Win32::UI::WindowsAndMessaging::*;

#[link(name = "ntdll")]
extern "system" {
    fn NtQueryInformationProcess(process: *mut c_void, class: i32, out: *mut c_void, len: u32, read: *mut u32) -> i32;
}

/// `PROCESS_BASIC_INFORMATION`.
#[repr(C)]
#[derive(Default)]
struct Basic {
    exit: usize,
    peb: usize,
    affinity: usize,
    priority: usize,
    pid: usize,
    parent: usize,
}

/// Lee `len` bytes de otro proceso.
fn read(process: HANDLE, addr: usize, len: usize) -> Option<Vec<u8>> {
    let mut out = vec![0u8; len];
    unsafe { ReadProcessMemory(process, addr as *const c_void, out.as_mut_ptr().cast(), len, None) }.ok()?;
    Some(out)
}

fn read_ptr(process: HANDLE, addr: usize) -> Option<usize> {
    Some(usize::from_ne_bytes(read(process, addr, size_of::<usize>())?.try_into().ok()?))
}

fn wide(bytes: &[u8]) -> Vec<u16> {
    bytes.chunks(2).filter_map(|b| Some(u16::from_ne_bytes(b.try_into().ok()?))).collect()
}

/// Un `UNICODE_STRING` de otro proceso: longitud en bytes y, 8 bytes después, dónde está el texto.
fn read_text(process: HANDLE, addr: usize) -> Option<String> {
    let len = u16::from_ne_bytes(read(process, addr, 2)?.try_into().ok()?);
    Some(String::from_utf16_lossy(&wide(&read(process, read_ptr(process, addr + 8)?, len.into())?)))
}

/// Separa una línea de órdenes con las reglas de Windows.
pub fn split(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    if line.trim().is_empty() {
        return out; // la API devolvería el programa actual
    }
    unsafe {
        let mut n = 0;
        let argv = CommandLineToArgvW(&HSTRING::from(line), &mut n);
        if !argv.is_null() {
            out.extend((0..n as usize).map(|i| String::from_utf16_lossy((*argv.add(i)).as_wide())));
            LocalFree(Some(HLOCAL(argv.cast())));
        }
    }
    out
}

// posiciones en RTL_USER_PROCESS_PARAMETERS de 64 bits: no cambian desde Windows Vista
const CWD: usize = 0x38;
const COMMAND: usize = 0x70;
const ENVIRONMENT: usize = 0x80;
const ENVIRONMENT_SIZE: usize = 0x3f0;

/// Proceso abierto, dónde están sus parámetros y el número de su padre.
fn parameters(pid: u32) -> Option<(Owned<HANDLE>, usize, u32)> {
    const PARAMETERS: usize = 0x20;
    let process = unsafe { Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, false, pid).ok()?) };
    let mut basic = Basic::default();
    let status = unsafe {
        NtQueryInformationProcess(process.0, 0, (&raw mut basic).cast(), size_of::<Basic>() as u32, std::ptr::null_mut())
    };
    if status < 0 || basic.peb == 0 {
        return None;
    }
    let params = read_ptr(*process, basic.peb + PARAMETERS)?;
    Some((process, params, basic.parent as u32))
}

fn command_line(pid: u32) -> Option<Vec<String>> {
    let (process, params, _) = parameters(pid)?;
    Some(split(&read_text(*process, params + COMMAND)?))
}

/// Padre, carpeta, orden y PATH de un proceso tuyo; del entorno solo se guarda PATH.
pub fn info(pid: u32) -> Option<ProcInfo> {
    let (process, params, ppid) = parameters(pid)?;
    let cwd = read_text(*process, params + CWD)?;
    let env = read_ptr(*process, params + ENVIRONMENT)
        .zip(read_ptr(*process, params + ENVIRONMENT_SIZE))
        .and_then(|(addr, len)| read(*process, addr, len.min(1 << 20)))
        .unwrap_or_default();
    let path = wide(&env).split(|c| *c == 0).find_map(|v| {
        let v = String::from_utf16_lossy(v);
        v.split_once('=').filter(|(k, _)| k.eq_ignore_ascii_case("PATH")).map(|(_, p)| p.to_string())
    });
    // «C:\» conserva su barra
    let short = cwd.trim_end_matches('\\');
    Some(ProcInfo {
        ppid: parent(pid, ppid),
        cwd: if short.ends_with(':') { cwd } else { short.into() },
        argv: split(&read_text(*process, params + COMMAND)?),
        path: path.unwrap_or_default(),
    })
}

/// El padre, o 0 si ya terminó y su número lo usa otro proceso más nuevo.
fn parent(pid: u32, ppid: u32) -> u32 {
    match (started(ppid), started(pid)) {
        (Some(p), Some(c)) if p <= c => ppid,
        _ => 0,
    }
}

fn created(process: HANDLE) -> Option<f64> {
    const EPOCH: f64 = 11_644_473_600.0; // de 1601 a 1970
    let (mut start, mut end, mut kernel, mut user) = Default::default();
    unsafe { GetProcessTimes(process, &mut start, &mut end, &mut kernel, &mut user) }.ok()?;
    Some(ticks(start) as f64 / 1e7 - EPOCH)
}

/// Hora (epoch) de arranque de un proceso; `None` si no existe o no es tuyo.
pub fn started(pid: u32) -> Option<f64> {
    created(*open_process(pid)?)
}

/// (pid, orden) de los procesos cuyo nombre, en minúsculas y sin `.exe`, interesa.
pub fn command_lines(wanted: impl Fn(&str) -> bool) -> Vec<(u32, Vec<String>)> {
    let mut pids = Vec::new();
    snapshot(|pid, _, name| {
        if wanted(&name.to_lowercase()) {
            pids.push(pid);
        }
    });
    pids.into_iter().filter_map(|pid| Some((pid, command_line(pid)?))).collect()
}

/// El proceso y sus padres.
pub fn ancestors(pid: u32) -> Vec<u32> {
    let mut parents = BTreeMap::new();
    snapshot(|pid, ppid, _| {
        parents.insert(pid, ppid);
    });
    let mut out = vec![pid];
    while let Some(&ppid) = parents.get(&out[out.len() - 1]) {
        let ppid = parent(out[out.len() - 1], ppid);
        if ppid == 0 || out.contains(&ppid) {
            break;
        }
        out.push(ppid);
    }
    out
}

/// Tabla de puertos TCP a la escucha de una familia de direcciones.
fn table(family: u32) -> Vec<u64> {
    let mut size = 0u32;
    loop {
        // u64 para que quede alineada
        let mut out = vec![0u64; (size as usize).div_ceil(8)];
        let ptr = (!out.is_empty()).then(|| out.as_mut_ptr().cast());
        match unsafe { GetExtendedTcpTable(ptr, &mut size, false, family, TCP_TABLE_OWNER_PID_LISTENER, 0) } {
            0 => return out,
            122 => {} // creció: se repite con el tamaño nuevo
            _ => return Vec::new(),
        }
    }
}

/// Puertos a la escucha con el formato de `ss -ltnpH`; el pid solo sale si el proceso se puede cerrar.
pub fn listeners() -> String {
    let mut rows: Vec<(String, u32, u32)> = Vec::new();
    let (v4, v6) = (table(AF_INET.0.into()), table(AF_INET6.0.into()));
    unsafe {
        if !v4.is_empty() {
            let t = v4.as_ptr().cast::<MIB_TCPTABLE_OWNER_PID>();
            for r in std::slice::from_raw_parts((&raw const (*t).table).cast::<MIB_TCPROW_OWNER_PID>(), (*t).dwNumEntries as usize) {
                rows.push((Ipv4Addr::from(r.dwLocalAddr.to_ne_bytes()).to_string(), r.dwLocalPort, r.dwOwningPid));
            }
        }
        if !v6.is_empty() {
            let t = v6.as_ptr().cast::<MIB_TCP6TABLE_OWNER_PID>();
            for r in std::slice::from_raw_parts((&raw const (*t).table).cast::<MIB_TCP6ROW_OWNER_PID>(), (*t).dwNumEntries as usize) {
                rows.push((format!("[{}]", Ipv6Addr::from(r.ucLocalAddr)), r.dwLocalPort, r.dwOwningPid));
            }
        }
    }
    let pids: BTreeSet<u32> = rows.iter().map(|r| r.2).collect();
    let mut owners = BTreeMap::new();
    snapshot(|pid, _, name| {
        if pids.contains(&pid) {
            let mine = unsafe { OpenProcess(PROCESS_TERMINATE, false, pid).map(|h| Owned::new(h)) }.is_ok();
            let id = if mine { format!(",pid={pid}") } else { String::new() };
            owners.insert(pid, format!("users:((\"{}\"{id}))", name.to_lowercase()));
        }
    });
    let mut out = String::new();
    for (host, port, pid) in rows {
        let port = u16::from_be(port as u16);
        let _ = writeln!(out, "LISTEN 0 0 {host}:{port} * {}", owners.get(&pid).map_or("", String::as_str));
    }
    out
}

/// Cierra un proceso si sigue siendo el que arrancó en `since`. Windows no tiene un aviso como SIGTERM para
/// programas de consola: se corta sin que pueda guardar.
pub fn kill(pid: u32, since: Option<f64>) -> bool {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let process = Owned::new(process);
        // con el proceso ya abierto, su número no puede pasar a otro
        let same = since.is_none_or(|s| created(*process).is_some_and(|c| (c - s).abs() <= 1.0));
        same && pid != std::process::id() && TerminateProcess(*process, 1).is_ok()
    }
}

/// Cierra un proceso y todo lo que lanzó. Primero el padre, para que no relance a sus hijos.
pub fn kill_tree(pid: u32, since: Option<f64>) {
    let mut all = Vec::new();
    snapshot(|pid, ppid, _| all.push((pid, ppid)));
    let mut tree = vec![(pid, since.or_else(|| started(pid)))];
    let mut i = 0;
    while i < tree.len() {
        let top = tree[i];
        for (child, ppid) in &all {
            let start = started(*child);
            if *ppid == top.0 && start >= top.1 && start.is_some() && !tree.iter().any(|t| t.0 == *child) {
                tree.push((*child, start));
            }
        }
        i += 1;
    }
    if kill(tree[0].0, tree[0].1) {
        for (pid, start) in &tree[1..] {
            kill(*pid, *start);
        }
    }
}

unsafe extern "system" fn collect(hwnd: HWND, out: LPARAM) -> BOOL {
    unsafe { (*(out.0 as *mut Vec<HWND>)).push(hwnd) };
    true.into()
}

/// Ventana visible del primero de `pids` que tenga una. La consola de un programa pertenece a la de su terminal.
pub fn window_of(pids: &[u32]) -> Option<HWND> {
    let mut all: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&raw mut all as isize));
        let owned: Vec<(u32, HWND)> = all
            .into_iter()
            .map(|w| {
                let mut pid = 0;
                GetWindowThreadProcessId(w, Some(&mut pid));
                (pid, GetAncestor(w, GA_ROOTOWNER))
            })
            .filter(|(_, w)| IsWindowVisible(*w).as_bool() && GetWindowTextLengthW(*w) > 0)
            .collect();
        // el Explorador lanza casi todo, pero sus ventanas no son del agente
        pids.iter()
            .filter(|p| super::system::process_name(**p).is_some_and(|n| !n.eq_ignore_ascii_case("explorer")))
            .find_map(|p| owned.iter().find(|(o, _)| o == p).map(|(_, w)| *w))
    }
}

/// Trae al frente la ventana de esos procesos.
pub fn focus(pids: &[u32]) -> bool {
    let Some(w) = window_of(pids) else { return false };
    unsafe {
        if IsIconic(w).as_bool() {
            let _ = ShowWindow(w, SW_RESTORE);
        }
        SetForegroundWindow(w).as_bool()
    }
}
