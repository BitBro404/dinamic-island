//! Procesador, memoria, procesos, discos, red, batería y permisos de cámara.

use crate::pages::data::{Battery, Drive};
use crate::services::ops::Disk;
use crate::services::sysmon::Raw;
use std::collections::HashMap;
use std::mem::size_of;
use std::time::Instant;
use windows::core::{Owned, HSTRING, PWSTR};
use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation};
use windows::Win32::Foundation::{FILETIME, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Ioctl::{FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, IOCTL_STORAGE_EJECT_MEDIA};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::DeviceIoControl;

/// Texto terminado en cero que devuelve la API.
pub fn text(raw: &[u16]) -> String {
    String::from_utf16_lossy(&raw[..raw.iter().position(|c| *c == 0).unwrap_or(raw.len())])
}

pub(super) fn ticks(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

pub(super) fn open_process(pid: u32) -> Option<Owned<HANDLE>> {
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok().map(|h| Owned::new(h)) }
}

fn stem(exe: &str) -> String {
    let file = exe.rsplit('\\').next().unwrap_or(exe);
    let end = file.len().saturating_sub(4);
    // hay programas del sistema en mayúsculas: «PING.EXE»
    if file.get(end..).is_some_and(|e| e.eq_ignore_ascii_case(".exe")) { file[..end].into() } else { file.into() }
}

/// Nombre del programa de un proceso, sin carpeta ni `.exe`.
pub fn process_name(pid: u32) -> Option<String> {
    let process = open_process(pid)?;
    let mut raw = [0u16; 1024];
    let mut len = raw.len() as u32;
    unsafe { QueryFullProcessImageNameW(*process, PROCESS_NAME_WIN32, PWSTR(raw.as_mut_ptr()), &mut len).ok()? };
    Some(stem(&String::from_utf16_lossy(&raw[..len as usize])))
}

/// (centésimas de segundo de CPU, RAM); `None` en procesos protegidos.
fn usage(pid: u32) -> Option<(u64, u64)> {
    let process = open_process(pid)?;
    let (mut start, mut end, mut kernel, mut user) = Default::default();
    let mut mem = PROCESS_MEMORY_COUNTERS::default();
    unsafe {
        GetProcessTimes(*process, &mut start, &mut end, &mut kernel, &mut user).ok()?;
        GetProcessMemoryInfo(*process, &mut mem, size_of::<PROCESS_MEMORY_COUNTERS>() as u32).ok()?;
    }
    Some(((ticks(kernel) + ticks(user)) / 100_000, mem.WorkingSetSize as u64))
}

/// Llama a `f` con (pid, pid del padre, nombre sin `.exe`) de cada proceso.
pub(super) fn snapshot(mut f: impl FnMut(u32, u32, String)) -> Option<()> {
    unsafe {
        let list = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?);
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(*list, &mut entry);
        while more.is_ok() {
            f(entry.th32ProcessID, entry.th32ParentProcessID, stem(&text(&entry.szExeFile)));
            more = Process32NextW(*list, &mut entry);
        }
    }
    Some(())
}

/// Lectura de CPU, memoria y procesos. La temperatura pide permisos de administrador.
pub fn sample() -> Option<Raw> {
    let (mut idle, mut kernel, mut user) = Default::default();
    let mut mem = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let mut procs = HashMap::new();
    unsafe {
        GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()?;
        GlobalMemoryStatusEx(&mut mem).ok()?;
    }
    snapshot(|pid, _, name| {
        if let Some((cpu, ram)) = usage(pid) {
            procs.insert(pid, (name, cpu, ram));
        }
    })?;
    Some(Raw {
        at: Instant::now(),
        cpu: (ticks(kernel) + ticks(user), ticks(idle)), // el tiempo de kernel ya incluye el inactivo
        procs,
        mem_total: mem.ullTotalPhys,
        mem_free: mem.ullAvailPhys,
        temp: None,
    })
}

/// Raíces («C:\») de las unidades de un tipo.
fn roots(kind: u32) -> Vec<String> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| format!("{}:\\", (b'A' + i) as char))
        .filter(|r| unsafe { GetDriveTypeW(&HSTRING::from(r.as_str())) } == kind)
        .collect()
}

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;

pub fn disks() -> Vec<Disk> {
    let read = |root: String| {
        let (mut avail, mut size, mut free) = (0, 0, 0);
        unsafe {
            GetDiskFreeSpaceExW(&HSTRING::from(root.as_str()), Some(&mut avail), Some(&mut size), Some(&mut free)).ok()?;
        }
        // las particiones de arranque están casi llenas siempre: no son discos tuyos
        (size >= 1 << 30).then(|| Disk {
            mount: root.trim_end_matches('\\').into(),
            used_pct: 100.0 * (size - free) as f64 / size as f64,
            avail,
            size,
        })
    };
    roots(DRIVE_FIXED).into_iter().filter_map(read).collect()
}

/// Memorias USB y tarjetas con algo dentro.
// shortcut: los discos USB que Windows trata como fijos no salen; mirar el tipo de bus si hacen falta
pub fn drives() -> Vec<Drive> {
    let read = |root: String| {
        let mut name = [0u16; 261];
        let path = HSTRING::from(root.as_str());
        unsafe { GetVolumeInformationW(&path, Some(&mut name), None, None, None, None).ok()? };
        let (name, letter) = (text(&name), root.trim_end_matches('\\'));
        let name = if name.is_empty() { "Unidad USB" } else { &name };
        Some(Drive {
            name: format!("{name} ({letter})"),
            icon: "drive-removable-media-symbolic".into(),
            mounted: true,
            id: root,
        })
    };
    roots(DRIVE_REMOVABLE).into_iter().filter_map(read).collect()
}

/// Expulsa una unidad. Si hay archivos abiertos no se puede bloquear, y no se toca.
pub fn eject(root: &str) -> bool {
    const READ_WRITE: u32 = 0x8000_0000 | 0x4000_0000;
    let device = HSTRING::from(format!("\\\\.\\{}", root.trim_end_matches('\\')));
    unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let open = CreateFileW(&device, READ_WRITE, share, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None);
        let Ok(volume) = open.map(|h| Owned::new(h)) else { return false };
        [FSCTL_LOCK_VOLUME, FSCTL_DISMOUNT_VOLUME, IOCTL_STORAGE_EJECT_MEDIA]
            .iter()
            .all(|code| DeviceIoControl(*volume, *code, None, 0, None, 0, None, None).is_ok())
    }
}

/// Interfaz con salida a Internet: (nombre, bytes recibidos, bytes enviados).
pub fn net_counters() -> Option<(String, u64, u64)> {
    const ANYWHERE: u32 = 0x0101_0101; // 1.1.1.1: solo consulta la tabla de rutas, no envía nada
    let mut row = MIB_IF_ROW2::default();
    unsafe {
        (GetBestInterface(ANYWHERE, &mut row.InterfaceIndex) == 0).then_some(())?;
        GetIfEntry2(&mut row).ok().ok()?;
    }
    Some((text(&row.Alias), row.InOctets, row.OutOctets))
}

/// ¿Es una VPN? Por tipo de adaptador y descripción, sin los túneles propios de Windows.
pub fn is_vpn(kind: u32, description: &str) -> bool {
    const PPP: u32 = 23;
    const VIRTUAL: u32 = 53;
    const TUNNEL: u32 = 131;
    let d = description.to_lowercase();
    if ["wan miniport", "teredo", "isatap", "6to4", "ip-https", "hyper-v", "wi-fi direct"].iter().any(|s| d.contains(s)) {
        return false;
    }
    matches!(kind, PPP | VIRTUAL | TUNNEL)
        || ["wireguard", "tailscale", "openvpn", "tap-windows", "vpn"].iter().any(|s| d.contains(s))
}

/// (VPN activas, hay Internet, IP local).
pub fn net_status() -> (Vec<String>, Option<bool>, String) {
    let mut vpns = Vec::new();
    unsafe {
        let mut table = std::ptr::null_mut();
        if GetIfTable2(&mut table).is_ok() {
            let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
            for r in rows.iter().filter(|r| r.OperStatus == IfOperStatusUp && is_vpn(r.Type, &text(&r.Description))) {
                vpns.push(crate::services::netmon::pretty_vpn(&text(&r.Alias)));
            }
            FreeMibTable(table.cast());
        }
    }
    vpns.sort();
    vpns.dedup();
    let online = NetworkInformation::GetInternetConnectionProfile()
        .and_then(|p| p.GetNetworkConnectivityLevel())
        .is_ok_and(|l| l == NetworkConnectivityLevel::InternetAccess);
    // un «connect» UDP no envía nada: solo elige la IP de salida
    let ip = std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect("1.1.1.1:53").and_then(|()| s.local_addr()))
        .map(|a| a.ip().to_string())
        .unwrap_or_default();
    (vpns, Some(online), ip)
}

pub fn battery() -> Battery {
    let mut s = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut s) }.is_err() {
        return Battery::default();
    }
    battery_from(s.BatteryFlag, s.BatteryLifePercent)
}

/// `flag`: 8 = cargando, 128 = sin batería, 255 = desconocido.
pub fn battery_from(flag: u8, percent: u8) -> Battery {
    if flag & 128 != 0 || percent > 100 {
        return Battery::default();
    }
    Battery { present: true, percent: percent.into(), charging: flag & 8 != 0, limit: None }
}

/// Texto del registro, del usuario o del equipo.
pub fn reg_text(machine: bool, key: &str, value: &str) -> Option<String> {
    let root = if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER };
    let mut out = [0u16; 256];
    let mut len = size_of_val(&out) as u32;
    let (key, value) = (HSTRING::from(key), HSTRING::from(value));
    let r = unsafe { RegGetValueW(root, &key, &value, RRF_RT_REG_SZ, None, Some(out.as_mut_ptr().cast()), Some(&mut len)) };
    r.is_ok().then(|| text(&out))
}

/// Valor numérico del registro del usuario.
pub fn reg_u32(key: &str, value: &str) -> Option<u32> {
    let (mut out, mut len) = (0u32, 4u32);
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(value),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut out).cast()),
            Some(&mut len),
        )
    };
    r.is_ok().then_some(out)
}

pub fn set_reg_u32(key: &str, value: &str, data: u32) -> bool {
    let (key, value) = (HSTRING::from(key), HSTRING::from(value));
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, &value, REG_DWORD.0, Some((&raw const data).cast()), 4) }.is_ok()
}

/// Apps que tienen la cámara abierta ahora, según el registro de permisos de Windows.
pub fn camera_users() -> Vec<String> {
    const STORE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam";
    let mut out = std::collections::BTreeSet::new();
    for (key, packaged) in [(STORE.to_string(), true), (format!(r"{STORE}\NonPackaged"), false)] {
        for name in subkeys(&key) {
            if in_use(&format!(r"{key}\{name}")) {
                out.insert(crate::services::privacy::pretty(&camera_app(&name, packaged)));
            }
        }
    }
    out.into_iter().collect()
}

/// `C:#Program Files#Zoom#Zoom.exe` → `Zoom`; `Microsoft.WindowsCamera_8wekyb3d8bbwe` → `WindowsCamera`.
pub fn camera_app(key: &str, packaged: bool) -> String {
    if packaged {
        let family = key.split('_').next().unwrap_or(key);
        family.rsplit('.').next().unwrap_or(family).into()
    } else {
        stem(&key.replace('#', "\\"))
    }
}

/// La hora de cierre vale 0 mientras está en uso.
fn in_use(key: &str) -> bool {
    let (mut stop, mut len) = (1u64, 8u32);
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            windows::core::w!("LastUsedTimeStop"),
            RRF_RT_REG_QWORD,
            None,
            Some((&raw mut stop).cast()),
            Some(&mut len),
        )
    };
    r.is_ok() && stop == 0
}

fn subkeys(key: &str) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(key), None, KEY_READ, &mut h).is_err() {
            return out;
        }
        let mut name = [0u16; 256];
        while RegEnumKeyW(h, out.len() as u32, Some(&mut name)).is_ok() {
            out.push(text(&name));
        }
        let _ = RegCloseKey(h);
    }
    out
}
