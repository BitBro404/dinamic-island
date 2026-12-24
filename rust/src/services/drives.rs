//! Medios extraíbles (USB, tarjetas SD, teléfonos) con el monitor de volúmenes de GIO.

use crate::pages::data::Drive;
#[cfg(not(windows))]
use gtk::gio::{self, prelude::*};

#[cfg(not(windows))]
pub fn volumes(vm: &gio::VolumeMonitor) -> Vec<gio::Volume> {
    let removable = |v: &gio::Volume| {
        let drive = v.drive();
        v.can_eject() || drive.is_some_and(|d| d.is_removable() || d.can_eject())
    };
    vm.volumes().into_iter().filter(removable).collect()
}

#[cfg(not(windows))]
pub fn id(v: &gio::Volume) -> String {
    v.identifier("unix-device")
        .unwrap_or_else(|| v.name())
        .into()
}

#[cfg(windows)]
pub fn list() -> Vec<Drive> {
    crate::platform::win::system::drives()
}

#[cfg(not(windows))]
pub fn list(vm: &gio::VolumeMonitor) -> Vec<Drive> {
    let icon = |v: &gio::Volume| {
        let themed = v.symbolic_icon().downcast::<gio::ThemedIcon>().ok()?;
        themed.names().first().map(|n| n.to_string())
    };
    volumes(vm)
        .iter()
        .map(|v| Drive {
            id: id(v),
            name: v.name().into(),
            icon: icon(v).unwrap_or_else(|| "drive-removable-media-symbolic".into()),
            mounted: v.get_mount().is_some(),
        })
        .collect()
}
