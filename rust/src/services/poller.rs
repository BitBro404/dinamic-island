//! Temporizadores compartidos: `every` / `soon` / `retry` / `stop`, en milisegundos.
//!
//! Espejo de `legacy/services/poller.py`; la inyección de `add`/`remove` permite probarlo sin GLib.
//! La API en segundos se conserva para los contratos antiguos y se convierte a ms.

use gtk::glib::{self, ControlFlow};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

type Fetch = dyn Fn();
type Add = dyn Fn(u32, bool, Rc<dyn Fn() -> bool>) -> u32;
type Remove = dyn Fn(u32);

#[derive(Default)]
struct Ids {
    every: Option<u32>,
    soon: Option<u32>,
    retry: Option<u32>,
}

/// Un sondeo con tres ranuras: periódica, próxima y reintento (como mucho uno en cola).
pub struct Poller {
    fetch: Rc<Fetch>,
    add: Box<Add>,
    remove: Box<Remove>,
    ids: Rc<RefCell<Ids>>,
}

impl Poller {
    pub fn new<F, A, R>(fetch: F, add: A, remove: R) -> Self
    where
        F: Fn() + 'static,
        A: Fn(u32, bool, Rc<dyn Fn() -> bool>) -> u32 + 'static,
        R: Fn(u32) + 'static,
    {
        Self {
            fetch: Rc::new(fetch),
            add: Box::new(add),
            remove: Box::new(remove),
            ids: Rc::new(RefCell::new(Ids::default())),
        }
    }

    /// Variante real sobre el main context de GLib. Los callbacks son locales: no exigimos `Send`.
    pub fn glib<F: Fn() + 'static>(fetch: F) -> Self {
        Self::new(
            fetch,
            |ms, repeat, cb| {
                let _ = repeat; // las vueltas únicas devuelven `false` y GLib las retira sola
                glib::timeout_add_local(Duration::from_millis(ms as u64), move || {
                    if cb() {
                        ControlFlow::Continue
                    } else {
                        ControlFlow::Break
                    }
                })
                .as_raw()
            },
            |id| unsafe {
                glib::ffi::g_source_remove(id);
            },
        )
    }

    fn drop_id(&mut self, slot: fn(&mut Ids) -> &mut Option<u32>) {
        let id = slot(&mut self.ids.borrow_mut()).take();
        if let Some(id) = id {
            (self.remove)(id);
        }
    }

    /// Consulta cada `ms` milisegundos, sustituyendo la vuelta periódica anterior.
    pub fn every_ms(&mut self, ms: u32) -> &mut Self {
        self.drop_id(|ids| &mut ids.every);
        let fetch = self.fetch.clone();
        let id = (self.add)(
            ms,
            true,
            Rc::new(move || {
                fetch();
                true
            }),
        );
        self.ids.borrow_mut().every = Some(id);
        self
    }

    /// Consulta una sola vez en `ms`, sustituyendo la vuelta «pronto» anterior.
    pub fn soon_ms(&mut self, ms: u32) -> &mut Self {
        self.drop_id(|ids| &mut ids.soon);
        let fetch = self.fetch.clone();
        let ids = self.ids.clone();
        let id = (self.add)(
            ms,
            false,
            Rc::new(move || {
                ids.borrow_mut().soon = None;
                fetch();
                false
            }),
        );
        self.ids.borrow_mut().soon = Some(id);
        self
    }

    /// Reintento tras un fallo; si ya hay uno en cola, no encola otro.
    pub fn retry_ms(&mut self, ms: u32) -> &mut Self {
        if self.ids.borrow().retry.is_some() {
            return self;
        }
        let fetch = self.fetch.clone();
        let ids = self.ids.clone();
        let id = (self.add)(
            ms,
            false,
            Rc::new(move || {
                ids.borrow_mut().retry = None;
                fetch();
                false
            }),
        );
        self.ids.borrow_mut().retry = Some(id);
        self
    }

    /// API heredada: los segundos se convierten a milisegundos.
    pub fn every(&mut self, secs: u32) -> &mut Self {
        self.every_ms(secs.saturating_mul(1000))
    }

    pub fn soon(&mut self, secs: u32) -> &mut Self {
        self.soon_ms(secs.saturating_mul(1000))
    }

    pub fn retry(&mut self, secs: u32) -> &mut Self {
        self.retry_ms(secs.saturating_mul(1000))
    }

    /// Cancela las tres vueltas. Seguro si se llama varias veces.
    pub fn stop(&mut self) {
        let ids = std::mem::take(&mut *self.ids.borrow_mut());
        for id in [ids.every, ids.soon, ids.retry].into_iter().flatten() {
            (self.remove)(id);
        }
    }
}
