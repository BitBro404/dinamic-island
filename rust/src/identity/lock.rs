//! Regla S2 para el sensor: mientras la sesión esté bloqueada la isla no se muestra.
//!
//! Es la misma semántica de `src/session.rs`, aislada aquí para que T9 sea puro y no
//! dependa de D-Bus. El cableo final puede reutilizar `session::LockGuard` si prefiere.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockEffect {
    Hide,
    Show,
    ClearClipboard,
}

#[derive(Debug, Default)]
pub struct LockGuard {
    locked: bool,
}

impl LockGuard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// Solo el cambio de estado produce efectos: `on_lock` se ejecuta una vez.
    pub fn set_locked(&mut self, locked: bool) -> Vec<LockEffect> {
        if locked == self.locked {
            return Vec::new();
        }
        self.locked = locked;
        if locked {
            vec![LockEffect::Hide, LockEffect::ClearClipboard]
        } else {
            vec![LockEffect::Show]
        }
    }

    /// Ocultaciones temporales (captura, grabación) nunca rompen el bloqueo.
    pub fn request_visible(&self, visible: bool) -> Option<LockEffect> {
        if visible && self.locked {
            return None;
        }
        Some(if visible {
            LockEffect::Show
        } else {
            LockEffect::Hide
        })
    }
}
