//! Procesador, memoria, procesos, discos, red, batería y permisos de cámara.

use crate::pages::data::{Battery, Drive};
use crate::services::ops::{Disk, Failed};
use crate::services::sysmon::Raw;
use std::collections::HashMap;
use std::mem::size_of;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;
use windows::core::{w, Error, Owned, HSTRING, PWSTR};
use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation};
use windows::Win32::Foundation::{FILETIME, HANDLE, WIN32_ERROR};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Services::*;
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

/// Ruta completa del programa de un proceso.
pub(super) fn process_path(pid: u32) -> Option<String> {
    let process = open_process(pid)?;
    let mut raw = [0u16; 1024];
    let mut len = raw.len() as u32;
    unsafe { QueryFullProcessImageNameW(*process, PROCESS_NAME_WIN32, PWSTR(raw.as_mut_ptr()), &mut len).ok()? };
    Some(String::from_utf16_lossy(&raw[..len as usize]))
}

fn stem(exe: &str) -> String {
    let file = exe.rsplit('\\').next().unwrap_or(exe);
    let end = file.len().saturating_sub(4);
    // hay programas del sistema en mayúsculas: «PING.EXE»
    if file.get(end..).is_some_and(|e| e.eq_ignore_ascii_case(".exe")) { file[..end].into() } else { file.into() }
}

/// Nombre del programa de un proceso, sin carpeta ni `.exe`.
pub fn process_name(pid: u32) -> Option<String> {
    process_path(pid).map(|p| stem(&p))
}

/// Un proceso, tal como lo cuenta Windows.
pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    pub session: u32,
    /// Programa, sin `.exe`.
    pub name: String,
    /// Tiempo de procesador, en unidades de 100 ns.
    pub cpu: u64,
    pub ram: u64,
    /// RAM que no comparte con nadie.
    pub own_ram: u64,
}

/// `SYSTEM_PROCESS_INFORMATION` de 64 bits, hasta el último campo que se usa.
#[repr(C)]
struct ProcEntry {
    next: u32,
    threads: u32,
    own_ram: u64,
    faults: u32,
    peak_threads: u32,
    cycles: u64,
    created: u64,
    user: u64,
    kernel: u64,
    name_len: u16, // en bytes
    name_max: u16,
    name: *const u16,
    priority: i32,
    pid: usize,
    parent: usize,
    handles: u32,
    session: u32,
    key: usize,
    peak_virtual: usize,
    virtual_size: usize,
    page_faults: u32,
    peak_ram: usize,
    ram: usize,
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(class: i32, out: *mut std::ffi::c_void, len: u32, need: *mut u32) -> i32;
}

/// Todos los procesos en una sola llamada: abrirlos uno a uno costaba varias veces más.
pub fn processes() -> Option<Vec<Proc>> {
    const PROCESSES: i32 = 5;
    const TOO_SMALL: i32 = 0xC000_0004_u32 as i32;
    let mut buf = vec![0u64; 64 << 10]; // 512 KB
    loop {
        let mut need = 0;
        match unsafe { NtQuerySystemInformation(PROCESSES, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut need) } {
            TOO_SMALL => buf.resize(need as usize / 8 + (8 << 10), 0), // pueden nacer procesos entretanto
            status if status < 0 => return None,
            _ => break,
        }
    }
    let mut out = Vec::new();
    let mut at = buf.as_ptr().cast::<u8>();
    loop {
        // SAFETY: Windows encadena las entradas con `next` dentro del búfer, alineadas a 8
        let e = unsafe { &*at.cast::<ProcEntry>() };
        // el 0 es el tiempo libre del procesador
        if e.pid != 0 && !e.name.is_null() {
            let name = unsafe { std::slice::from_raw_parts(e.name, e.name_len as usize / 2) };
            out.push(Proc {
                pid: e.pid as u32,
                parent: e.parent as u32,
                session: e.session,
                name: stem(&String::from_utf16_lossy(name)),
                cpu: e.kernel + e.user,
                ram: e.ram as u64,
                own_ram: e.own_ram,
            });
        }
        if e.next == 0 {
            return Some(out);
        }
        at = unsafe { at.add(e.next as usize) };
    }
}

struct Thermal(PDH_HQUERY, PDH_HCOUNTER);
// SAFETY: PDH deja usar una consulta desde cualquier hilo; el `Mutex` evita que sean dos a la vez.
unsafe impl Send for Thermal {}

/// Contador de zonas térmicas; `None` si este equipo no lo tiene.
static THERMAL: LazyLock<Mutex<Option<Thermal>>> = LazyLock::new(|| {
    let mut t = Thermal(Default::default(), Default::default());
    let path = w!(r"\Thermal Zone Information(*)\High Precision Temperature");
    let ok = unsafe { PdhOpenQueryW(None, 0, &mut t.0) == 0 && PdhAddEnglishCounterW(t.0, path, 0, &mut t.1) == 0 };
    Mutex::new(ok.then_some(t))
});

/// Décimas de kelvin → °C, sin las lecturas imposibles de algunos equipos.
pub fn celsius(tenths: i64) -> Option<f64> {
    let c = tenths as f64 / 10.0 - 273.15;
    (1.0..=125.0).contains(&c).then_some(c)
}

/// La zona más caliente. La publica el fabricante: no siempre es el procesador.
pub fn temperature() -> Option<f64> {
    let guard = THERMAL.lock().unwrap_or_else(|e| e.into_inner());
    let t = guard.as_ref()?;
    let (mut size, mut count) = (0, 0);
    unsafe {
        (PdhCollectQueryData(t.0) == 0).then_some(())?;
        (PdhGetFormattedCounterArrayW(t.1, PDH_FMT_LARGE, &mut size, &mut count, None) == PDH_MORE_DATA).then_some(())?;
        let mut buf = vec![0u64; size as usize / 8 + 1];
        let items = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        (PdhGetFormattedCounterArrayW(t.1, PDH_FMT_LARGE, &mut size, &mut count, Some(items)) == 0).then_some(())?;
        let items = std::slice::from_raw_parts(items, count as usize);
        items.iter().filter_map(|i| celsius(i.FmtValue.Anonymous.largeValue)).max_by(f64::total_cmp)
    }
}

/// ¿Un servicio parado cuenta como caído? Solo los automáticos que terminaron con error.
pub fn service_failed(automatic: bool, by_event: bool, code: u32) -> bool {
    const NEVER_STARTED: u32 = 1077;
    automatic && !by_event && code != 0 && code != NEVER_STARTED
}

/// Servicios de Windows caídos, con su nombre visible y el error.
pub fn failed_services() -> Option<Vec<Failed>> {
    const OWN_CODE: u32 = 1066; // el servicio da un código suyo
    // las estructuras llevan punteros: el búfer va alineado a 8
    unsafe fn bytes(buf: &mut [u64]) -> &mut [u8] {
        std::slice::from_raw_parts_mut(buf.as_mut_ptr().cast(), buf.len() * 8)
    }
    let mut out = Vec::new();
    unsafe {
        let scm = Owned::new(OpenSCManagerW(None, None, SC_MANAGER_ENUMERATE_SERVICE).ok()?);
        let mut buf = vec![0u64; 32 << 10]; // 256 KB, el máximo que admite
        let (mut need, mut count) = (0, 0);
        let list = Some(bytes(&mut buf));
        EnumServicesStatusExW(*scm, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_INACTIVE, list, &mut need, &mut count, None, None).ok()?;
        for s in std::slice::from_raw_parts(buf.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(), count as usize) {
            let code = s.ServiceStatusProcess.dwWin32ExitCode;
            if !service_failed(true, false, code) {
                continue;
            }
            let Ok(h) = OpenServiceW(*scm, s.lpServiceName, SERVICE_QUERY_CONFIG) else { continue };
            let service = Owned::new(h);
            let (mut config, mut triggers) = (vec![0u64; 1 << 10], vec![0u64; 1 << 10]); // 8 KB, el máximo que admiten
            let config_ptr = config.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
            if QueryServiceConfigW(*service, Some(config_ptr), 8 << 10, &mut need).is_err() {
                continue;
            }
            let by_event = QueryServiceConfig2W(*service, SERVICE_CONFIG_TRIGGER_INFO, Some(bytes(&mut triggers)), &mut need).is_ok()
                && (*triggers.as_ptr().cast::<SERVICE_TRIGGER_INFO>()).cTriggers > 0;
            if service_failed((*config_ptr).dwStartType == SERVICE_AUTO_START, by_event, code) {
                let desc = match code {
                    OWN_CODE => format!("error propio {}", s.ServiceStatusProcess.dwServiceSpecificExitCode),
                    _ => format!("{} ({code})", Error::from_hresult(WIN32_ERROR(code).to_hresult()).message().trim_end_matches('.')),
                };
                out.push(Failed { unit: s.lpDisplayName.to_string().unwrap_or_default(), user: false, desc });
            }
        }
    }
    out.sort();
    Some(out)
}

/// Lectura de CPU, memoria, procesos y temperatura.
pub fn sample() -> Option<Raw> {
    let (mut idle, mut kernel, mut user) = Default::default();
    let mut mem = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let procs: HashMap<_, _> = processes()?.into_iter().map(|p| (p.pid, (p.name, p.cpu / 100_000, p.ram))).collect();
    unsafe {
        GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()?;
        GlobalMemoryStatusEx(&mut mem).ok()?;
    }
    Some(Raw {
        at: Instant::now(),
        cpu: (ticks(kernel) + ticks(user), ticks(idle)), // el tiempo de kernel ya incluye el inactivo
        procs,
        mem_total: mem.ullTotalPhys,
        mem_free: mem.ullAvailPhys,
        temp: temperature(),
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

/// ¿Es un disco conectado por USB? Preguntarlo no necesita permisos ni lee el disco.
fn on_usb(root: &str) -> bool {
    let device = HSTRING::from(format!("\\\\.\\{}", root.trim_end_matches('\\')));
    let query = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceProperty, QueryType: PropertyStandardQuery, ..Default::default() };
    let mut out = [0u32; 256];
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
    unsafe {
        let open = CreateFileW(&device, 0, share, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None);
        let Ok(volume) = open.map(|h| Owned::new(h)) else { return false };
        let (input, len) = (Some((&raw const query).cast()), size_of_val(&query) as u32);
        let (output, room, mut used) = (Some(out.as_mut_ptr().cast()), size_of_val(&out) as u32, 0);
        DeviceIoControl(*volume, IOCTL_STORAGE_QUERY_PROPERTY, input, len, output, room, Some(&mut used), None).is_ok()
            && used as usize >= size_of::<STORAGE_DEVICE_DESCRIPTOR>()
            && (*out.as_ptr().cast::<STORAGE_DEVICE_DESCRIPTOR>()).BusType == BusTypeUsb
    }
}

/// Memorias USB, tarjetas con algo dentro y discos USB.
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
    let disks = roots(DRIVE_FIXED).into_iter().filter(|r| on_usb(r));
    roots(DRIVE_REMOVABLE).into_iter().chain(disks).filter_map(read).collect()
}

/// Los discos USB los expulsa Windows: abre su ventana «Quitar hardware de forma segura».
pub fn eject_with_windows(root: &str) -> bool {
    let fixed = unsafe { GetDriveTypeW(&HSTRING::from(root)) } == DRIVE_FIXED;
    fixed && super::open_with("rundll32.exe", "shell32.dll,Control_RunDLL hotplug.dll")
}

/// Expulsa una memoria o tarjeta. Si hay archivos abiertos no se puede bloquear, y no se toca.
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
