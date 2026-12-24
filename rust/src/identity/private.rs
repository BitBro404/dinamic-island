//! Escritura atómica y privada: `0700` para carpetas, `0600` para archivos.
//!
//! No hay nada de cámara aquí: solo bytes ya seleccionados por el llamador.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

pub fn private_dir(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Abre el archivo solo para su dueño, aunque ya existiera con otros permisos. En Windows eso lo dan los permisos
/// heredados de la carpeta del usuario (`%LOCALAPPDATA%`), donde vive todo lo que se guarda con esto.
pub fn open_private(options: &mut OpenOptions, path: &Path) -> io::Result<File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let file = options.mode(0o600).open(path)?;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        Ok(file)
    }
    #[cfg(not(unix))]
    options.open(path)
}

pub fn write_private(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp = Path::new(&tmp);
    let result = (|| {
        let mut file = open_private(OpenOptions::new().write(true).create(true).truncate(true), tmp)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub fn finite_vector(value: &[f64]) -> Option<Vec<f64>> {
    if value.is_empty() || !value.iter().all(|v| v.is_finite()) {
        return None;
    }
    Some(value.to_vec())
}
