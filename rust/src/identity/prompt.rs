//! Pregunta «¿Eras tú?»: la foto vive solo en memoria y se descarta al responder o caducar.

use super::models::PROMPT_TIMEOUT;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptSource {
    Doubt,
    Daily,
}

impl PromptSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Doubt => "doubt",
            Self::Daily => "daily",
        }
    }
}

pub struct Prompt {
    pub frame: Vec<u8>,
    pub feature: Vec<f64>,
    pub expires: f64,
    pub source: PromptSource,
}

impl Prompt {
    pub fn new(frame: Vec<u8>, feature: Vec<f64>, now: f64, source: PromptSource) -> Self {
        Self {
            frame,
            feature,
            expires: now + PROMPT_TIMEOUT,
            source,
        }
    }

    pub fn expired(&self, now: f64) -> bool {
        now >= self.expires
    }
}

/// No muestra los bytes de la foto en `Debug`: sin secretos en logs.
impl fmt::Debug for Prompt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Prompt")
            .field("frame_bytes", &self.frame.len())
            .field("feature_len", &self.feature.len())
            .field("expires", &self.expires)
            .field("source", &self.source)
            .finish()
    }
}
