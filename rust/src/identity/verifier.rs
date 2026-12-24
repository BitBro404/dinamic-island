//! Comparación de embeddings y bandas de decisión. Sin OpenCV: el reconocedor se inyecta.

use super::gallery::Gallery;
use super::models::{DOUBT, ME};
use std::cell::Cell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Identity {
    Me,
    Other,
    Unknown,
}

impl Identity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Me => "me",
            Self::Other => "other",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Face {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Face {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub fn area(self) -> f64 {
        self.w * self.h
    }
}

/// Adaptador real: `frame` son bytes en RAM (por ejemplo `Mat::data_bytes()`).
pub trait Recognizer {
    fn feature(&self, frame: &[u8], face: &Face) -> Option<Vec<f64>>;
    fn score(&self, a: &[f64], b: &[f64]) -> f64;
}

/// Contrato que consume el sensor de presencia; admite dobles sin cámara ni modelos.
pub trait IdentityCheck {
    fn available(&self) -> bool;
    fn has_recognizer(&self) -> bool;
    fn inspect(&self, frame: &[u8], faces: &[Face]) -> (Identity, Option<Vec<f64>>);
    fn enroll_feature(&self, frame: &[u8], faces: &[Face]) -> Option<Vec<f64>>;
}

#[derive(Debug)]
pub struct IdentityVerifier<R> {
    gallery: Gallery,
    recognizer: Option<R>,
    me: f64,
    doubt: f64,
    error: Cell<Option<&'static str>>,
}

impl<R: Recognizer> IdentityVerifier<R> {
    pub fn new(gallery: Gallery, recognizer: Option<R>) -> Self {
        Self {
            gallery,
            recognizer,
            me: ME,
            doubt: DOUBT,
            error: Cell::new(None),
        }
    }

    pub fn error(&self) -> Option<&'static str> {
        self.error.get()
    }

    pub fn verify(&self, frame: &[u8], faces: &[Face]) -> Identity {
        self.inspect(frame, faces).0
    }

    /// Mejor coincidencia entre todas las caras y todas las plantillas de la galería.
    pub fn inspect(&self, frame: &[u8], faces: &[Face]) -> (Identity, Option<Vec<f64>>) {
        let (Some(rec), true) = (self.recognizer.as_ref(), self.gallery.enrolled()) else {
            return (Identity::Unknown, None);
        };
        if faces.is_empty() {
            return (Identity::Unknown, None);
        }
        let templates = self.gallery.templates();
        let mut best = f64::NEG_INFINITY;
        let mut best_feature = None;
        for face in faces {
            let Some(feature) = rec.feature(frame, face) else {
                continue;
            };
            for template in &templates {
                let score = rec.score(&feature, template);
                if score.is_finite() && score > best {
                    best = score;
                    best_feature = Some(feature.clone());
                }
            }
        }
        let Some(feature) = best_feature else {
            self.set_error();
            return (Identity::Unknown, None);
        };
        let label = if best >= self.me {
            Identity::Me
        } else if best < self.doubt {
            Identity::Other
        } else {
            Identity::Unknown
        };
        (label, Some(feature))
    }

    /// Embedding de la cara más grande para registrar o calibrar.
    pub fn enroll_feature(&self, frame: &[u8], faces: &[Face]) -> Option<Vec<f64>> {
        let rec = self.recognizer.as_ref()?;
        let largest = faces.iter().max_by(|a, b| {
            a.area()
                .partial_cmp(&b.area())
                .unwrap_or(std::cmp::Ordering::Equal)
        })?;
        match rec.feature(frame, largest) {
            Some(feature) => Some(feature),
            None => {
                self.set_error();
                None
            }
        }
    }

    pub fn gallery(&self) -> &Gallery {
        &self.gallery
    }

    fn set_error(&self) {
        // Mensaje fijo: nunca se propagan rutas, solicitudes ni datos de la cámara.
        self.error.set(Some("No se pudo comparar la cara"));
    }
}

impl<R: Recognizer> IdentityCheck for IdentityVerifier<R> {
    fn available(&self) -> bool {
        self.recognizer.is_some() && self.gallery.enrolled()
    }

    fn has_recognizer(&self) -> bool {
        self.recognizer.is_some()
    }

    fn inspect(&self, frame: &[u8], faces: &[Face]) -> (Identity, Option<Vec<f64>>) {
        IdentityVerifier::inspect(self, frame, faces)
    }

    fn enroll_feature(&self, frame: &[u8], faces: &[Face]) -> Option<Vec<f64>> {
        IdentityVerifier::enroll_feature(self, frame, faces)
    }
}

/// Traducción exacta a `(seen, busy)` para `PresenceLogic.face`.
///
/// Con duda o sin datos, `busy = true`: la isla nunca bloquea a ciegas.
pub fn decide(
    identity: Option<Identity>,
    detected: Option<bool>,
    busy: bool,
    enrolled: bool,
) -> (bool, bool) {
    if busy {
        return (false, true);
    }
    if !enrolled {
        return (detected.unwrap_or(false), false);
    }
    match identity {
        Some(Identity::Me) => (true, false),
        Some(Identity::Other) => (false, false),
        Some(Identity::Unknown) | None => (false, true),
    }
}
