//! Ajustes rápidos, Wi-Fi y Bluetooth. Todo bloquea: llamar desde un hilo.

use super::system::{reg_u32, set_reg_u32};
use super::wait;
use crate::pages::data::{BtDevice, WifiNet};
use crate::services::quick::Quick;
use std::sync::Mutex;
use windows::core::{w, Owned, Result, HSTRING, PWSTR};
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice, BluetoothMajorClass, BluetoothMinorClass};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Devices::WiFi::{WiFiAdapter, WiFiAvailableNetwork, WiFiConnectionStatus, WiFiReconnectionKind};
use windows::Networking::Connectivity::{NetworkAuthenticationType, NetworkInformation};
use windows::Security::Credentials::PasswordCredential;
use windows::Win32::Foundation::{HANDLE, LPARAM, WPARAM};
use windows::Win32::System::Power::*;
use windows::Win32::System::Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0};
use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};

const LIMIT_MS: u64 = 5000;
const THEME: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

fn radio(kind: RadioKind) -> Result<Option<Radio>> {
    let all = wait(&Radio::GetRadiosAsync()?, LIMIT_MS)?;
    Ok(all.into_iter().find(|r| r.Kind().is_ok_and(|k| k == kind)))
}

fn radio_on(kind: RadioKind) -> Option<bool> {
    Some(radio(kind).ok()??.State().ok()? == RadioState::On)
}

fn flip_radio(kind: RadioKind) -> Result<()> {
    let Some(r) = radio(kind)? else { return Ok(()) };
    let new = if r.State()? == RadioState::On { RadioState::Off } else { RadioState::On };
    wait(&r.SetStateAsync(new)?, LIMIT_MS).map(|_| ())
}

/// (red Wi-Fi conectada, hay cable).
fn active() -> Result<(String, bool)> {
    let p = NetworkInformation::GetInternetConnectionProfile()?;
    if p.IsWlanConnectionProfile()? {
        return Ok((p.ProfileName()?.to_string_lossy(), false));
    }
    const ETHERNET: u32 = 6;
    Ok((String::new(), p.NetworkAdapter()?.IanaInterfaceType()? == ETHERNET))
}

/// Icono según la clase que anuncia el dispositivo.
pub fn bt_icon(major: BluetoothMajorClass, minor: BluetoothMinorClass) -> &'static str {
    match (major, minor) {
        (BluetoothMajorClass::AudioVideo, BluetoothMinorClass::AudioVideoHeadphones) => "audio-headphones-symbolic",
        (BluetoothMajorClass::AudioVideo, BluetoothMinorClass::AudioVideoLoudspeaker) => "audio-speakers-symbolic",
        (BluetoothMajorClass::AudioVideo, _) => "audio-headset-symbolic",
        (BluetoothMajorClass::Phone, _) => "phone-symbolic",
        (BluetoothMajorClass::Computer, _) => "computer-symbolic",
        (BluetoothMajorClass::Peripheral, BluetoothMinorClass::PeripheralJoystick | BluetoothMinorClass::PeripheralGamepad) => {
            "input-gaming-symbolic"
        }
        _ => "bluetooth-active-symbolic",
    }
}

fn paired() -> Result<Vec<BtDevice>> {
    let mut out: Vec<BtDevice> = Vec::new();
    let mut add = |name: HSTRING, icon: &str, on: BluetoothConnectionStatus, id: HSTRING| {
        let connected = on == BluetoothConnectionStatus::Connected;
        let name = name.to_string_lossy();
        // algunos salen dos veces: por Bluetooth clásico y por el de bajo consumo
        match out.iter_mut().find(|d| d.name == name) {
            Some(d) => d.connected |= connected,
            None => out.push(BtDevice { name, icon: icon.into(), connected, path: id.to_string_lossy(), ..Default::default() }),
        }
    };
    let list = |filter: &HSTRING| wait(&DeviceInformation::FindAllAsyncAqsFilter(filter)?, LIMIT_MS);
    for info in list(&BluetoothDevice::GetDeviceSelectorFromPairingState(true)?)? {
        let Ok(d) = BluetoothDevice::FromIdAsync(&info.Id()?).and_then(|op| wait(&op, LIMIT_MS)) else { continue };
        let class = d.ClassOfDevice()?;
        add(info.Name()?, bt_icon(class.MajorClass()?, class.MinorClass()?), d.ConnectionStatus()?, info.Id()?);
    }
    for info in list(&BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?)? {
        let Ok(d) = BluetoothLEDevice::FromIdAsync(&info.Id()?).and_then(|op| wait(&op, LIMIT_MS)) else { continue };
        add(info.Name()?, "bluetooth-active-symbolic", d.ConnectionStatus()?, info.Id()?);
    }
    out.sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
    Ok(out)
}

/// Petición que evita la suspensión mientras está abierta; Windows la suelta si la isla termina.
struct Awake(#[allow(dead_code)] Owned<HANDLE>);
// SAFETY: un `HANDLE` del proceso vale en cualquiera de sus hilos.
unsafe impl Send for Awake {}
static AWAKE: Mutex<Option<Awake>> = Mutex::new(None);

fn stay_awake() -> Result<Awake> {
    let reason = REASON_CONTEXT {
        Version: 0,
        Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
        Reason: REASON_CONTEXT_0 { SimpleReasonString: PWSTR(w!("Isla dinámica: mantener despierto").0.cast_mut()) },
    };
    unsafe {
        let h = Owned::new(PowerCreateRequest(&reason)?);
        PowerSetRequest(*h, PowerRequestDisplayRequired)?;
        PowerSetRequest(*h, PowerRequestSystemRequired)?;
        Ok(Awake(h))
    }
}

// shortcut: no molestar, luz nocturna, avión y ahorro no tienen API pública; sus casillas no salen
pub fn quick() -> Quick {
    let (wifi_active, wired) = active().unwrap_or_default();
    let bt = radio_on(RadioKind::Bluetooth);
    Quick {
        wifi: radio_on(RadioKind::WiFi),
        wifi_active,
        wired,
        bt,
        bt_devices: if bt == Some(true) { paired().unwrap_or_default() } else { Vec::new() },
        dark: reg_u32(THEME, "AppsUseLightTheme").map(|light| light == 0),
        awake: Some(AWAKE.lock().unwrap_or_else(|e| e.into_inner()).is_some()),
        ..Default::default()
    }
}

pub fn toggle(key: &str) {
    match key {
        "wifi" => drop(flip_radio(RadioKind::WiFi)),
        "bt" => drop(flip_radio(RadioKind::Bluetooth)),
        "dark" => {
            let light = u32::from(reg_u32(THEME, "AppsUseLightTheme") == Some(0));
            for value in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
                set_reg_u32(THEME, value, light);
            }
            let area = w!("ImmersiveColorSet");
            unsafe {
                SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(area.0 as isize), SMTO_ABORTIFHUNG, 500, None);
            }
        }
        "awake" => {
            let mut state = AWAKE.lock().unwrap_or_else(|e| e.into_inner());
            *state = if state.is_some() { None } else { stay_awake().ok() };
        }
        _ => {}
    }
}

const NO_LOCATION: &str = "Permite la ubicación en Windows para ver las redes";

fn adapter() -> Result<Option<WiFiAdapter>> {
    Ok(wait(&WiFiAdapter::FindAllAdaptersAsync()?, LIMIT_MS)?.into_iter().next())
}

fn networks() -> Result<Vec<WifiNet>> {
    let Some(adapter) = adapter()? else { return Ok(Vec::new()) };
    adapter.ScanAsync()?.join()?;
    let mut known = Vec::new();
    for p in NetworkInformation::GetConnectionProfiles()? {
        if p.IsWlanConnectionProfile()? {
            known.push(p.ProfileName()?.to_string_lossy());
        }
    }
    let current = active().unwrap_or_default().0;
    let read = |n: WiFiAvailableNetwork| -> Result<WifiNet> {
        let ssid = n.Ssid()?.to_string_lossy();
        let auth = n.SecuritySettings()?.NetworkAuthenticationType()?;
        Ok(WifiNet {
            signal: (2.0 * (n.NetworkRssiInDecibelMilliwatts()? + 100.0)).clamp(0.0, 100.0) as i32,
            inuse: ssid == current,
            secure: !matches!(auth, NetworkAuthenticationType::None | NetworkAuthenticationType::Open80211 | NetworkAuthenticationType::Owe),
            known: known.contains(&ssid),
            ssid,
        })
    };
    let found = adapter.NetworkReport()?.AvailableNetworks()?;
    Ok(found.into_iter().filter_map(|n| read(n).ok()).filter(|n| !n.ssid.is_empty()).collect())
}

pub fn scan() -> std::result::Result<Vec<WifiNet>, String> {
    use windows::Win32::Foundation::E_ACCESSDENIED;
    networks().map_err(|e| if e.code() == E_ACCESSDENIED { NO_LOCATION.into() } else { "No se pudieron buscar redes".into() })
}

fn join_network(net: &WifiNet, password: Option<&str>) -> Result<WiFiConnectionStatus> {
    let missing = WiFiConnectionStatus::NetworkNotAvailable;
    let Some(adapter) = adapter()? else { return Ok(missing) };
    let found = adapter.NetworkReport()?.AvailableNetworks()?;
    let same = |n: &WiFiAvailableNetwork| n.Ssid().is_ok_and(|s| s == *net.ssid.as_str());
    let Some(target) = found.into_iter().find(same) else { return Ok(missing) };
    let always = WiFiReconnectionKind::Automatic;
    let op = match password {
        Some(p) => {
            let credential = PasswordCredential::new()?;
            credential.SetPassword(&HSTRING::from(p))?;
            adapter.ConnectWithPasswordCredentialAsync(&target, always, &credential)?
        }
        None => adapter.ConnectAsync(&target, always)?,
    };
    wait(&op, 40_000)?.ConnectionStatus()
}

pub fn connect(net: &WifiNet, password: Option<&str>) -> std::result::Result<(), String> {
    match join_network(net, password) {
        Ok(WiFiConnectionStatus::Success) => Ok(()),
        // la página pide la clave de nuevo cuando ve «contraseña»
        Ok(WiFiConnectionStatus::InvalidCredential) => Err("No se pudo conectar (¿contraseña?)".into()),
        _ => Err("No se pudo conectar".into()),
    }
}
