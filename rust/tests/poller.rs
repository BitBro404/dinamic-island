//! Contratos del `Poller` compartido (espejo de `legacy/services/poller.py`).

use isla_dinamica::services::poller::Poller;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Default)]
struct FakeClock {
    next: RefCell<u32>,
    removed: RefCell<Vec<u32>>,
    ms: RefCell<Vec<u32>>,
    callbacks: RefCell<HashMap<u32, Rc<dyn Fn() -> bool>>>,
    repeats: RefCell<HashMap<u32, bool>>,
}

impl FakeClock {
    fn add(&self, ms: u32, repeat: bool, cb: Rc<dyn Fn() -> bool>) -> u32 {
        assert!(ms > 0, "un sondeo con 0 milisegundos quemaría CPU");
        self.ms.borrow_mut().push(ms);
        let id = *self.next.borrow() + 1;
        *self.next.borrow_mut() = id;
        self.callbacks.borrow_mut().insert(id, cb);
        self.repeats.borrow_mut().insert(id, repeat);
        id
    }

    fn remove(&self, id: u32) {
        self.removed.borrow_mut().push(id);
        self.callbacks.borrow_mut().remove(&id);
        self.repeats.borrow_mut().remove(&id);
    }

    fn fire(&self, id: u32) -> bool {
        let cb = self
            .callbacks
            .borrow()
            .get(&id)
            .cloned()
            .expect("source vivo");
        let repeat = *self.repeats.borrow().get(&id).expect("source vivo");
        let sigue = cb();
        if !sigue || !repeat {
            self.callbacks.borrow_mut().remove(&id);
        }
        sigue
    }

    fn ids(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self.callbacks.borrow().keys().copied().collect();
        ids.sort_unstable();
        ids
    }
}

fn poller(clock: &Rc<FakeClock>) -> (Poller, Rc<RefCell<u32>>) {
    let n = Rc::new(RefCell::new(0));
    let counter = n.clone();
    let add = |clock: Rc<FakeClock>| move |secs, repeat, cb| clock.add(secs, repeat, cb);
    let remove = |clock: Rc<FakeClock>| move |id| clock.remove(id);
    let p = Poller::new(
        move || *counter.borrow_mut() += 1,
        add(clock.clone()),
        remove(clock.clone()),
    );
    (p, n)
}

#[test]
fn every_reemplaza_la_vuelta_anterior_y_sigue_vivo() {
    let clock = Rc::new(FakeClock::default());
    let (mut p, n) = poller(&clock);
    p.every(5);
    assert_eq!(clock.ids(), [1]);
    assert!(clock.fire(1));
    assert_eq!(*n.borrow(), 1);
    p.every(3);
    assert_eq!(clock.removed.borrow().as_slice(), [1]);
    assert_eq!(clock.ids(), [2]);
    p.stop();
    assert!(clock.ids().is_empty());
}

#[test]
fn soon_dispara_una_sola_vez_y_se_cancela() {
    let clock = Rc::new(FakeClock::default());
    let (mut p, n) = poller(&clock);
    p.soon(2);
    p.soon(4);
    assert_eq!(clock.removed.borrow().as_slice(), [1]);
    assert!(!clock.fire(2));
    assert_eq!(*n.borrow(), 1);
    assert!(clock.ids().is_empty());
}

#[test]
fn retry_no_encola_dos_reintentos() {
    let clock = Rc::new(FakeClock::default());
    let (mut p, n) = poller(&clock);
    p.retry(1);
    p.retry(1);
    assert_eq!(clock.ids(), [1]);
    assert!(!clock.fire(1));
    assert_eq!(*n.borrow(), 1);
    p.retry(1);
    assert_eq!(clock.ids(), [2]);
    p.stop();
    assert!(clock.ids().is_empty());
}

#[test]
fn intervalos_en_milisegundos_comparten_las_mismas_ranuras() {
    let clock = Rc::new(FakeClock::default());
    let (mut p, _n) = poller(&clock);
    p.every_ms(1500).soon_ms(400).retry_ms(120_000);
    assert_eq!(clock.ms.borrow().as_slice(), [1500, 400, 120_000]);
    assert_eq!(clock.ids(), [1, 2, 3]);
    // La API heredada en segundos sigue viva y se convierte a ms.
    p.every(2).soon(3);
    assert!(!clock.fire(3)); // el reintento previo se consumió antes de encolar otro
    p.retry(4);
    assert_eq!(
        clock.ms.borrow().as_slice(),
        [1500, 400, 120_000, 2000, 3000, 4000]
    );
    p.stop();
}

#[test]
fn stop_es_idempotente_y_no_dispara_fetch() {
    let clock = Rc::new(FakeClock::default());
    let (mut p, n) = poller(&clock);
    p.every(5).soon(1).retry(2);
    assert_eq!(clock.ids(), [1, 2, 3]);
    p.stop();
    p.stop();
    assert!(clock.ids().is_empty());
    assert_eq!(*n.borrow(), 0);
}
