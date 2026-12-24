//! Galería local de identidad: una plantilla ancla y hasta cinco muestras rotativas.
//!
//! En disco solo hay vectores y metadatos: nunca imágenes. Formato inmutable:
//! `{"version":1,"anchor":[...],"samples":[{"embedding":[...],"when":f64}],"next_sample_at":f64}`.

use super::models::MAX_ROTATING;
use super::private::{finite_vector, private_dir, write_private};
use serde::Serialize;
use serde_json::Value;
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sample {
    pub embedding: Vec<f64>,
    pub when: f64,
}

impl Sample {
    pub fn new(embedding: Vec<f64>, when: f64) -> Self {
        Self { embedding, when }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GalleryError {
    Write,
}

impl fmt::Display for GalleryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "No se pudo guardar la galería")
    }
}

impl std::error::Error for GalleryError {}

#[derive(Debug, Clone)]
pub struct Gallery {
    path: PathBuf,
    anchor: Option<Vec<f64>>,
    samples: Vec<Sample>,
    next: f64,
}

impl Gallery {
    pub fn load(path: impl Into<PathBuf>) -> Self {
        let mut gallery = Self {
            path: path.into(),
            anchor: None,
            samples: Vec::new(),
            next: 0.0,
        };
        gallery.read();
        gallery
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn enrolled(&self) -> bool {
        self.anchor.is_some()
    }

    pub fn anchor(&self) -> Option<&[f64]> {
        self.anchor.as_deref()
    }

    pub fn samples(&self) -> &[Sample] {
        &self.samples
    }

    pub fn next_sample_at(&self) -> f64 {
        self.next
    }

    pub fn templates(&self) -> Vec<Vec<f64>> {
        let Some(anchor) = self.anchor.as_ref() else {
            return Vec::new();
        };
        let mut templates = Vec::with_capacity(1 + self.samples.len());
        templates.push(anchor.clone());
        templates.extend(self.samples.iter().map(|s| s.embedding.clone()));
        templates
    }

    /// La primera muestra es el ancla; las demás rotan y se conservan las cinco últimas.
    pub fn add(&mut self, embedding: &[f64], when: f64) -> Result<bool, GalleryError> {
        let Some(vector) = finite_vector(embedding) else {
            return Ok(false);
        };
        if self.enrolled() {
            self.samples.push(Sample::new(vector, when));
            let excess = self.samples.len().saturating_sub(MAX_ROTATING);
            if excess > 0 {
                self.samples.drain(..excess);
            }
        } else {
            self.anchor = Some(vector);
        }
        self.save()?;
        Ok(true)
    }

    pub fn set_next_sample_at(&mut self, when: f64) -> Result<(), GalleryError> {
        self.next = if when.is_finite() { when } else { 0.0 };
        self.save()
    }

    pub fn clear(&mut self) {
        self.anchor = None;
        self.samples.clear();
        self.next = 0.0;
        let _ = std::fs::remove_file(&self.path);
    }

    fn read(&mut self) {
        let Ok(text) = std::fs::read_to_string(&self.path) else {
            return;
        };
        let Ok(Value::Object(data)) = serde_json::from_str::<Value>(&text) else {
            return;
        };
        if data.get("version").and_then(Value::as_i64) != Some(1) {
            return;
        }
        self.next = data
            .get("next_sample_at")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .unwrap_or(0.0);
        let Some(anchor) = data.get("anchor").and_then(json_vector) else {
            return;
        };
        self.anchor = Some(anchor);
        let mut samples = Vec::new();
        if let Some(Value::Array(raw)) = data.get("samples") {
            for item in raw {
                let Some(sample) = item.as_object() else {
                    continue;
                };
                let Some(embedding) = sample.get("embedding").and_then(json_vector) else {
                    continue;
                };
                let when = sample
                    .get("when")
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0);
                samples.push(Sample::new(embedding, when));
            }
        }
        let excess = samples.len().saturating_sub(MAX_ROTATING);
        if excess > 0 {
            samples.drain(..excess);
        }
        self.samples = samples;
    }

    fn save(&self) -> Result<(), GalleryError> {
        if let Some(parent) = self.path.parent() {
            private_dir(parent).map_err(|_| GalleryError::Write)?;
        }
        #[derive(Serialize)]
        struct Saved<'a> {
            version: u8,
            anchor: Option<&'a [f64]>,
            samples: &'a [Sample],
            next_sample_at: f64,
        }
        let body = serde_json::to_vec(&Saved {
            version: 1,
            anchor: self.anchor.as_deref(),
            samples: &self.samples,
            next_sample_at: self.next,
        })
        .map_err(|_| GalleryError::Write)?;
        write_private(&self.path, &body).map_err(|_| GalleryError::Write)
    }
}

fn json_vector(value: &Value) -> Option<Vec<f64>> {
    let Value::Array(items) = value else {
        return None;
    };
    let numbers: Option<Vec<f64>> = items
        .iter()
        .map(|v| v.as_f64().filter(|n| n.is_finite()))
        .collect();
    finite_vector(&numbers?)
}
