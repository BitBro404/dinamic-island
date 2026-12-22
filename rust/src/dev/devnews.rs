//! Novedades de desarrollo sin ver: encienden un punto hasta que se abre la sección o se hace pull.

use std::collections::BTreeSet;

#[derive(Default, Debug)]
pub struct DevNews {
    items: BTreeSet<(String, String)>,
}

impl DevNews {
    pub const KINDS: [&'static str; 2] = ["behind", "pr"];

    pub fn pending(&self) -> bool {
        !self.items.is_empty()
    }

    pub fn count(&self, kind: Option<&str>) -> usize {
        self.items
            .iter()
            .filter(|(k, _)| kind.is_none_or(|want| want == k))
            .count()
    }

    /// Marca una novedad; devuelve si era nueva.
    pub fn mark(&mut self, kind: &str, key: &str) -> bool {
        if !Self::KINDS.contains(&kind) {
            return false;
        }
        self.items.insert((kind.to_string(), key.to_string()))
    }

    /// Apaga todas las novedades, o solo las de un tipo; devuelve si hubo cambio.
    pub fn seen(&mut self, kind: Option<&str>) -> bool {
        let before = self.items.len();
        self.items
            .retain(|(k, _)| kind.is_some_and(|want| want != k));
        before != self.items.len()
    }

    /// Tras revisar los repos, apaga los «behind» que ya no están detrás; devuelve si hubo cambio.
    pub fn still_behind(&mut self, paths: &[String]) -> bool {
        let before = self.items.len();
        self.items
            .retain(|(k, key)| k != "behind" || paths.contains(key));
        before != self.items.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punto() {
        let mut d = DevNews::default();
        assert!(d.mark("pr", "P1"));
        assert!(!d.mark("pr", "P1"));
        d.seen(Some("pr"));
        assert!(!d.pending());
    }
}
