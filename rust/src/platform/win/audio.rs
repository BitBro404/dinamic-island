//! Volumen, apps que suenan o usan el micrófono y sonido de la salida (WASAPI).

use super::system::process_name;
use crate::services::privacy::pretty;
use std::collections::BTreeSet;
use windows::core::{Interface, Result};
use windows::Win32::Foundation::S_OK;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

fn devices() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn output() -> Result<IMMDevice> {
    unsafe { devices()?.GetDefaultAudioEndpoint(eRender, eConsole) }
}

fn activate<T: Interface>(device: &IMMDevice) -> Result<T> {
    unsafe { device.Activate(CLSCTX_ALL, None) }
}

/// Control de volumen de la salida elegida.
pub fn endpoint() -> Result<IAudioEndpointVolume> {
    activate(&output()?)
}

pub fn volume(e: &IAudioEndpointVolume) -> Result<(f64, bool)> {
    unsafe { Ok((e.GetMasterVolumeLevelScalar()?.into(), e.GetMute()?.as_bool())) }
}

pub fn step(delta: f64) -> Result<()> {
    set_volume(volume(&endpoint()?)?.0 + delta)
}

pub fn set_volume(value: f64) -> Result<()> {
    unsafe { endpoint()?.SetMasterVolumeLevelScalar(value.clamp(0.0, 1.0) as f32, std::ptr::null()) }
}

pub fn toggle_mute() -> Result<()> {
    let e = endpoint()?;
    unsafe { e.SetMute(!e.GetMute()?.as_bool(), std::ptr::null()) }
}

/// Salidas (o micrófonos) conectados. Abrirlos es lo caro: conviene guardarlos unos segundos.
pub fn managers(mic: bool) -> Result<Vec<IAudioSessionManager2>> {
    unsafe {
        let list = devices()?.EnumAudioEndpoints(if mic { eCapture } else { eRender }, DEVICE_STATE_ACTIVE)?;
        (0..list.GetCount()?).map(|i| activate(&list.Item(i)?)).collect()
    }
}

/// Apps con un flujo abierto en alguno.
pub fn users(managers: &[IAudioSessionManager2]) -> Result<Vec<String>> {
    let mut names = BTreeSet::new();
    unsafe {
        for m in managers {
            let sessions = m.GetSessionEnumerator()?;
            for j in 0..sessions.GetCount()? {
                let s: IAudioSessionControl2 = sessions.GetSession(j)?.cast()?;
                let pid = s.GetProcessId().unwrap_or(0);
                if s.GetState()? != AudioSessionStateActive || s.IsSystemSoundsSession() == S_OK || pid == std::process::id() {
                    continue;
                }
                names.extend(process_name(pid).map(|n| pretty(&n)));
            }
        }
    }
    Ok(names.into_iter().collect())
}

/// Escucha lo que suena por la salida, a 8 kHz y en mono. Nada sale de la memoria.
pub struct Loopback {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    id: String,
}

fn id(device: &IMMDevice) -> Result<String> {
    unsafe {
        let raw = device.GetId()?;
        let id = raw.to_string().unwrap_or_default();
        windows::Win32::System::Com::CoTaskMemFree(Some(raw.0.cast()));
        Ok(id)
    }
}

impl Loopback {
    pub fn new() -> Result<Self> {
        const RATE: u32 = 8000;
        const BUFFER: i64 = 2_000_000; // 200 ms, en unidades de 100 ns
        let format = WAVEFORMATEX {
            wFormatTag: 1, // PCM
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        let device = output()?;
        let client: IAudioClient = activate(&device)?;
        unsafe {
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER, 0, &format, None)?;
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Self { client, capture, id: id(&device)? })
        }
    }

    /// Sigue siendo la salida elegida.
    pub fn current(&self) -> bool {
        output().and_then(|d| id(&d)).is_ok_and(|i| i == self.id)
    }

    /// Añade a `out` las muestras nuevas; ninguna si no suena nada.
    pub fn read(&self, out: &mut Vec<i16>) -> Result<()> {
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    out.resize(out.len() + frames as usize, 0);
                } else {
                    out.extend_from_slice(std::slice::from_raw_parts(data.cast::<i16>(), frames as usize));
                }
                self.capture.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}
