//! Modelos YuNet/SFace de OpenCV Zoo: constantes exactas y descarga verificada.
//! El hash lo calcula GLib; las pruebas inyectan otro.

use super::private::{private_dir, write_private};
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use gtk::glib;

pub const ME: f64 = 0.363;
pub const DOUBT: f64 = 0.25;
pub const MAX_ROTATING: usize = 5;
pub const RECENT_INPUT: f64 = 60.0;
pub const PROMPT_TIMEOUT: f64 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelSpec {
    pub name: &'static str,
    pub size: usize,
    pub sha256: &'static str,
    pub url: &'static str,
}

pub const YUNET: ModelSpec = ModelSpec {
    name: "face_detection_yunet_2023mar.onnx",
    size: 232_589,
    sha256: "8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4",
    url: "https://media.githubusercontent.com/media/opencv/opencv_zoo/main/models/face_detection_yunet/face_detection_yunet_2023mar.onnx",
};

pub const SFACE: ModelSpec = ModelSpec {
    name: "face_recognition_sface_2021dec.onnx",
    size: 38_696_353,
    sha256: "0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79",
    url: "https://media.githubusercontent.com/media/opencv/opencv_zoo/main/models/face_recognition_sface/face_recognition_sface_2021dec.onnx",
};

pub const MODELS: [(&str, ModelSpec); 2] = [("yunet", YUNET), ("sface", SFACE)];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    Download(&'static str),
    Hash(&'static str),
    Io(&'static str),
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Download(name) => write!(f, "No se pudo descargar {name}"),
            Self::Hash(name) => write!(f, "{name} no pasó la verificación"),
            Self::Io(what) => write!(f, "No se pudo escribir {what}"),
        }
    }
}

impl std::error::Error for ModelError {}

pub fn sha256sum_hex(data: &[u8]) -> String {
    glib::compute_checksum_for_data(glib::ChecksumType::Sha256, data).map(String::from).unwrap_or_default()
}

fn valid(path: &Path, spec: &ModelSpec, sha256: &impl Fn(&[u8]) -> String) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    bytes.len() == spec.size && sha256(&bytes) == spec.sha256
}

/// Descarga lo que falte, verifica tamaño y SHA-256 y devuelve las rutas por clave.
///
/// `fetch` y `sha256` son inyectables: sin red en pruebas y sin secretos en mensajes.
pub fn ensure_models<F, H>(
    fetch: &F,
    directory: &Path,
    sha256: H,
    specs: &[(&str, ModelSpec)],
) -> Result<BTreeMap<String, PathBuf>, ModelError>
where
    F: Fn(&str) -> Result<Vec<u8>, ()>,
    H: Fn(&[u8]) -> String,
{
    private_dir(directory).map_err(|_| ModelError::Io("modelos"))?;
    let mut paths = BTreeMap::new();
    for (key, spec) in specs {
        let path = directory.join(spec.name);
        if valid(&path, spec, &sha256) {
            paths.insert((*key).to_string(), path);
            continue;
        }
        let data = fetch(spec.url).map_err(|_| ModelError::Download(spec.name))?;
        if data.len() != spec.size || sha256(&data) != spec.sha256 {
            return Err(ModelError::Hash(spec.name));
        }
        write_private(&path, &data).map_err(|_| ModelError::Io(spec.name))?;
        paths.insert((*key).to_string(), path);
    }
    Ok(paths)
}
