//! T9: presencia e identidad facial, lógica pura e inyectable.
//!
//! El módulo aún no está cableado en `src/lib.rs` (T11 añadirá `pub mod identity;`).
//! Mientras tanto `tests/identity_a.rs` lo incluye por ruta. Todo lo que aquí ocurre es
//! CPU y RAM: ni cámara, ni OpenCV real, ni D-Bus, ni escritura de imágenes al disco.

pub mod gallery;
pub mod lock;
pub mod models;
pub mod presence;
pub mod private;
pub mod prompt;
pub mod schedule;
pub mod verifier;

pub use gallery::{Gallery, GalleryError, Sample};
pub use lock::{LockEffect, LockGuard};
pub use models::{
    ensure_models, sha256sum_hex, ModelError, ModelSpec, DOUBT, MAX_ROTATING, ME, MODELS,
    PROMPT_TIMEOUT, RECENT_INPUT, SFACE, YUNET,
};
pub use presence::{
    check_after, presence_label, Actions, Capture, Clock, Detector, PresenceConfig, PresenceDeps,
    PresenceLogic, PresenceService, CHECK_EVERY, LOCK_FAILED,
};
pub use prompt::{Prompt, PromptSource};
pub use schedule::{in_schedule, next_sample_time, parse_hhmm, WallTime};
pub use verifier::{decide, Face, Identity, IdentityCheck, IdentityVerifier, Recognizer};
