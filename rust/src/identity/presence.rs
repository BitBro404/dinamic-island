//! Lógica de presencia y orquestación del sensor con reloj, detector, identidad y acciones inyectados.
//!
//! No hay cámara, OpenCV, D-Bus ni hilos: el bucle real llama a `tick()` y aplica las acciones.

use super::gallery::Gallery;
use super::models::RECENT_INPUT;
use super::prompt::{Prompt, PromptSource};
use super::schedule::{in_schedule, next_sample_time, WallTime};
use super::verifier::{decide, Identity, IdentityCheck};

pub const CHECK_EVERY: f64 = 10.0;
pub const LOCK_FAILED: &str = "No se pudo bloquear la sesión: la pantalla sigue encendida";

pub const STATE_OFF: &str = "off";
pub const STATE_NO_CV: &str = "no_cv";
pub const STATE_OFF_HOURS: &str = "off_hours";
pub const STATE_PAUSED: &str = "paused";
pub const STATE_ACTIVE: &str = "active";
pub const STATE_WATCHING: &str = "watching";
pub const STATE_PRESENT: &str = "present";
pub const STATE_WARNING: &str = "warning";
pub const STATE_LOCK: &str = "lock";
pub const STATE_LOCKED: &str = "locked";
pub const STATE_LOCK_FAILED: &str = "lock_failed";
pub const STATE_OTHER: &str = "other";
pub const STATE_CONFIRM: &str = "confirm";

pub fn presence_label(state: &str) -> &'static str {
    match state {
        STATE_OFF => "Apagado",
        STATE_NO_CV => "Sin OpenCV",
        STATE_OFF_HOURS => "Fuera de horario",
        STATE_PAUSED => "En pausa",
        STATE_ACTIVE | STATE_WATCHING => "Vigilando",
        STATE_PRESENT => "Te ve",
        STATE_WARNING => "Bloqueando",
        STATE_LOCKED => "Bloqueado",
        STATE_LOCK_FAILED => "No se pudo bloquear",
        STATE_OTHER => "Otra persona",
        STATE_CONFIRM => "¿Eras tú?",
        _ => "",
    }
}

/// Segundos sin input antes de empezar a mirar: deja varias revisiones antes del aviso.
pub fn check_after(minutes: f64, warn: f64) -> f64 {
    (minutes * 60.0 - warn - 20.0).clamp(10.0, 60.0)
}

#[derive(Debug, Clone)]
pub struct PresenceLogic {
    pub minutes: f64,
    pub warn: f64,
    pub check_after: f64,
    idle_since: Option<f64>,
    ok_at: f64,
    last_face: f64,
    last_check: f64,
    seen: bool,
    paused: f64,
    locked: bool,
    state: &'static str,
}

impl Default for PresenceLogic {
    fn default() -> Self {
        Self {
            minutes: 5.0,
            warn: 30.0,
            check_after: 60.0,
            idle_since: None,
            ok_at: f64::NEG_INFINITY,
            last_face: f64::NEG_INFINITY,
            last_check: f64::NEG_INFINITY,
            seen: false,
            paused: 0.0,
            locked: false,
            state: STATE_ACTIVE,
        }
    }
}

impl PresenceLogic {
    pub fn input_idle(&mut self, now: f64) {
        self.idle_since = Some(now - self.check_after);
    }

    pub fn input_active(&mut self, _now: f64) {
        self.idle_since = None;
        self.locked = false;
        self.seen = false;
    }

    /// `seen = Some(bool)`; `None` significa «no se puede saber» y con `busy` cuenta como presente.
    pub fn face(&mut self, now: f64, seen: Option<bool>, busy: bool) {
        self.last_check = now;
        self.seen = seen.unwrap_or(false) || busy;
        if self.seen {
            self.last_face = now;
        }
    }

    pub fn pause_until(&mut self, when: f64) {
        self.paused = when;
    }

    pub fn state(&self) -> &'static str {
        self.state
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    fn absent_from(&self) -> f64 {
        self.idle_since
            .unwrap_or(f64::NEG_INFINITY)
            .max(self.ok_at)
            .max(self.last_face)
    }

    pub fn step(&mut self, now: f64, scheduled: bool) -> &'static str {
        if self.paused > now || !scheduled {
            self.ok_at = now;
            self.state = if self.paused > now {
                STATE_PAUSED
            } else {
                STATE_OFF_HOURS
            };
            return self.state;
        }
        if self.state == STATE_PAUSED || self.state == STATE_OFF_HOURS {
            self.ok_at = now;
        }
        if self.locked {
            self.state = STATE_LOCKED;
        } else if self.idle_since.is_none() {
            self.state = STATE_ACTIVE;
        } else {
            let gone = now - self.absent_from();
            let limit = self.minutes * 60.0;
            if gone >= limit {
                self.locked = true;
                self.state = STATE_LOCK;
            } else if gone >= limit - self.warn {
                self.state = STATE_WARNING;
            } else {
                self.state = if self.seen {
                    STATE_PRESENT
                } else {
                    STATE_WATCHING
                };
            }
        }
        self.state
    }

    pub fn needs_check(&self, now: f64) -> bool {
        (self.state == STATE_WATCHING || self.state == STATE_PRESENT || self.state == STATE_WARNING)
            && now - self.last_check >= CHECK_EVERY
    }

    pub fn seconds_left(&self, now: f64) -> Option<f64> {
        if self.idle_since.is_none()
            || self.locked
            || self.state == STATE_PAUSED
            || self.state == STATE_OFF_HOURS
        {
            return None;
        }
        Some((self.minutes * 60.0 - (now - self.absent_from())).max(0.0))
    }
}

#[derive(Debug, Clone)]
pub struct PresenceConfig {
    pub minutes: f64,
    pub warn: f64,
    pub paused_until: f64,
    pub start: String,
    pub end: String,
    pub days: Vec<u8>,
    /// Reconocer mi rostro (con galería); apagado, cualquier cara cuenta como presente.
    pub identity: bool,
}

impl Default for PresenceConfig {
    fn default() -> Self {
        Self {
            minutes: 5.0,
            warn: 30.0,
            paused_until: 0.0,
            start: "08:00".into(),
            end: "18:00".into(),
            days: vec![0, 1, 2, 3, 4],
            identity: true,
        }
    }
}

pub trait Clock {
    /// Reloj monótono para la cuenta atrás y la caducidad del prompt.
    fn now(&self) -> f64;
    /// Hora local para el horario y la muestra diaria.
    fn wall(&self) -> WallTime;
    /// epoch segundos para `paused_until` y `next_sample_at`.
    fn epoch(&self) -> f64;
}

#[derive(Debug, Clone)]
pub struct Capture {
    /// Foto en RAM; nunca se escribe en disco.
    pub frame: Vec<u8>,
    pub faces: Vec<super::verifier::Face>,
}

pub trait Detector {
    fn available(&self) -> bool;
    /// `None`: llamada, cámara ocupada o error -> fail-open.
    fn capture(&mut self) -> Option<Capture>;
}

/// Efectos de plataforma. El cableo T11 los implementa con `platform/` y `session.rs`.
pub trait Actions {
    fn lock(&mut self) -> bool;
    fn screen_off(&mut self) {}
    fn screen_on(&mut self) {}
    fn on_lock(&mut self) {}
    fn clear_clipboard(&mut self) {}
    fn changed(&mut self) {}
}

pub struct PresenceDeps {
    clock: Box<dyn Clock>,
    detector: Box<dyn Detector>,
    verifier: Option<Box<dyn IdentityCheck>>,
    actions: Box<dyn Actions>,
    enabled: Box<dyn Fn() -> bool>,
    busy: Box<dyn Fn() -> bool>,
    rand: Box<dyn Fn() -> f64>,
}

impl PresenceDeps {
    pub fn new<C, D, A>(clock: C, detector: D, actions: A) -> Self
    where
        C: Clock + 'static,
        D: Detector + 'static,
        A: Actions + 'static,
    {
        Self {
            clock: Box::new(clock),
            detector: Box::new(detector),
            verifier: None,
            actions: Box::new(actions),
            enabled: Box::new(|| true),
            busy: Box::new(|| false),
            rand: Box::new(|| 0.5),
        }
    }

    pub fn with_verifier<V: IdentityCheck + 'static>(mut self, verifier: V) -> Self {
        self.verifier = Some(Box::new(verifier));
        self
    }

    pub fn with_enabled<F: Fn() -> bool + 'static>(mut self, enabled: F) -> Self {
        self.enabled = Box::new(enabled);
        self
    }

    pub fn with_busy<F: Fn() -> bool + 'static>(mut self, busy: F) -> Self {
        self.busy = Box::new(busy);
        self
    }

    pub fn with_rand<F: Fn() -> f64 + 'static>(mut self, rand: F) -> Self {
        self.rand = Box::new(rand);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Notice {
    Pending,
}

type Shown = (String, Option<i64>, Option<String>, Option<Notice>);

pub struct PresenceService {
    pub config: PresenceConfig,
    pub logic: PresenceLogic,
    clock: Box<dyn Clock>,
    detector: Box<dyn Detector>,
    verifier: Option<Box<dyn IdentityCheck>>,
    gallery: Gallery,
    actions: Box<dyn Actions>,
    enabled: Box<dyn Fn() -> bool>,
    busy: Box<dyn Fn() -> bool>,
    rand: Box<dyn Fn() -> f64>,
    state: &'static str,
    error: Option<String>,
    screen_off: bool,
    lock_failed: bool,
    enrolling: bool,
    pending: Option<Prompt>,
    last_input_at: Option<f64>,
    shown: Option<Shown>,
}

impl PresenceService {
    pub fn new(gallery: Gallery, config: PresenceConfig, deps: PresenceDeps) -> Self {
        let check = check_after(config.minutes, config.warn);
        let logic = PresenceLogic {
            minutes: config.minutes,
            warn: config.warn,
            check_after: check,
            ..PresenceLogic::default()
        };
        Self {
            config,
            logic,
            clock: deps.clock,
            detector: deps.detector,
            verifier: deps.verifier,
            gallery,
            actions: deps.actions,
            enabled: deps.enabled,
            busy: deps.busy,
            rand: deps.rand,
            state: STATE_ACTIVE,
            error: None,
            screen_off: false,
            lock_failed: false,
            enrolling: false,
            pending: None,
            last_input_at: None,
            shown: None,
        }
    }

    pub fn state(&self) -> &'static str {
        self.state
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn screen_off(&self) -> bool {
        self.screen_off
    }

    pub fn lock_failed(&self) -> bool {
        self.lock_failed
    }

    pub fn pending(&self) -> Option<&Prompt> {
        self.pending.as_ref()
    }

    pub fn gallery(&self) -> &Gallery {
        &self.gallery
    }

    pub fn gallery_mut(&mut self) -> &mut Gallery {
        &mut self.gallery
    }

    pub fn config_mut(&mut self) -> &mut PresenceConfig {
        &mut self.config
    }

    pub fn set_enrolling(&mut self, enrolling: bool) {
        self.enrolling = enrolling;
    }

    pub fn seconds_left(&self) -> Option<f64> {
        if self.state != STATE_WATCHING
            && self.state != STATE_PRESENT
            && self.state != STATE_WARNING
        {
            return None;
        }
        self.logic.seconds_left(self.clock.now())
    }

    pub fn input_idle(&mut self, now: f64) {
        self.logic.input_idle(now);
    }

    pub fn input_active(&mut self, now: f64) {
        self.logic.input_active(now);
        self.last_input_at = Some(now);
        self.lock_failed = false;
        self.error = None;
        if self.screen_off {
            self.screen_off = false;
            self.actions.screen_on();
        }
        self.notify();
    }

    /// Registro/calibración sin cámara: se inyecta el embedding ya calculado.
    pub fn enroll(&mut self, feature: &[f64], when: f64) -> bool {
        let added = self.gallery.add(feature, when).unwrap_or(false);
        if added {
            self.schedule_sample();
        }
        added
    }

    pub fn answer(&mut self, yes: bool) {
        let Some(prompt) = self.pending.take() else {
            return;
        };
        let now = self.clock.now();
        if yes
            && self
                .gallery
                .add(&prompt.feature, self.clock.epoch())
                .is_err()
        {
            self.error = Some("No se pudo guardar la muestra".into());
        }
        self.logic.face(now, Some(true), false);
        if self.state != STATE_LOCKED {
            self.state = STATE_PRESENT;
        }
        self.notify();
    }

    pub fn clear_identity(&mut self) {
        self.gallery.clear();
        self.pending = None;
        self.error = None;
        if self.state == STATE_CONFIRM {
            self.state = STATE_ACTIVE;
        }
        self.notify();
    }

    pub fn tick(&mut self) {
        let now = self.clock.now();
        self.sync();
        if !self.config.identity {
            self.pending = None; // sin reconocimiento no hay «¿Eras tú?»
        }
        let enabled = (self.enabled)();
        if !enabled || !self.detector.available() {
            self.logic.ok_at = now;
            self.state = if enabled { STATE_NO_CV } else { STATE_OFF };
            self.error = if enabled {
                Some("Sin OpenCV".into())
            } else {
                None
            };
            self.notify();
            return;
        }

        self.error = None;
        let config = self.config.clone();
        let paused = self.clock.epoch() < config.paused_until;
        self.logic.pause_until(if paused { now + 1.0 } else { 0.0 });
        let scheduled = in_schedule(self.clock.wall(), &config.start, &config.end, &config.days);
        let mut state = self.logic.step(now, scheduled);

        if self.logic.needs_check(now) {
            let busy = (self.busy)();
            if busy || self.enrolling || self.pending.is_some() {
                self.logic.face(now, None, true);
            } else {
                match self.detector.capture() {
                    None => self.logic.face(now, None, true),
                    Some(capture) => {
                        let seen = Some(!capture.faces.is_empty());
                        let enrolled = seen == Some(true)
                            && self.config.identity
                            && self.gallery.enrolled()
                            && self.verifier.as_ref().is_some_and(|v| v.available());
                        let (label, feature) = if enrolled {
                            self.verifier
                                .as_ref()
                                .map(|v| v.inspect(&capture.frame, &capture.faces))
                                .unwrap_or((Identity::Unknown, None))
                        } else {
                            (Identity::Unknown, None)
                        };
                        let (use_seen, use_busy) = decide(
                            if enrolled { Some(label) } else { None },
                            seen,
                            seen.is_none(),
                            enrolled,
                        );
                        self.logic.face(now, Some(use_seen), use_busy);
                        if label == Identity::Unknown {
                            if let Some(feature) = feature {
                                self.pending = Some(Prompt::new(
                                    capture.frame,
                                    feature,
                                    now,
                                    PromptSource::Doubt,
                                ));
                            }
                        }
                    }
                }
            }
            state = self.logic.step(now, scheduled);
        } else if scheduled
            && self.state != STATE_PAUSED
            && self.state != STATE_OFF_HOURS
            && !self.enrolling
            && self.pending.is_none()
            && self.daily_due(now)
            && !(self.busy)()
        {
            if let Some(capture) = self.detector.capture() {
                if !capture.faces.is_empty() {
                    let feature = self
                        .verifier
                        .as_ref()
                        .and_then(|v| v.enroll_feature(&capture.frame, &capture.faces));
                    if let Some(feature) = feature {
                        self.pending = Some(Prompt::new(
                            capture.frame,
                            feature,
                            now,
                            PromptSource::Daily,
                        ));
                        self.schedule_sample();
                    }
                }
            }
        }

        let mut expired = false;
        if let Some(prompt) = self.pending.as_ref() {
            expired = prompt.expired(now);
        }
        if expired {
            self.pending = None;
        } else if self.pending.is_some()
            && state != STATE_LOCKED
            && state != STATE_WARNING
            && state != STATE_LOCK_FAILED
        {
            state = STATE_CONFIRM;
        }

        if state == STATE_LOCK {
            // S2: solo se apaga la pantalla si el bloqueo se logró; `on_lock` va una vez.
            let locked = self.actions.lock();
            self.actions.on_lock();
            self.actions.clear_clipboard();
            if locked {
                self.screen_off = true;
                self.actions.screen_off();
                state = STATE_LOCKED;
            } else {
                self.lock_failed = true;
                state = STATE_LOCK_FAILED;
                self.error = Some(LOCK_FAILED.into());
            }
        } else if state == STATE_LOCKED && self.lock_failed {
            state = STATE_LOCK_FAILED;
            self.error = Some(LOCK_FAILED.into());
        }
        self.state = state;
        self.notify();
    }

    fn sync(&mut self) {
        self.logic.minutes = self.config.minutes;
        self.logic.warn = self.config.warn;
        self.logic.check_after = check_after(self.config.minutes, self.config.warn);
    }

    fn daily_due(&self, now: f64) -> bool {
        let recent = self
            .last_input_at
            .is_some_and(|at| now - at >= 0.0 && now - at <= RECENT_INPUT);
        self.config.identity
            && self.gallery.enrolled()
            && self.verifier.as_ref().is_some_and(|v| v.has_recognizer())
            && recent
            && self.gallery.next_sample_at() > 0.0
            && self.clock.epoch() >= self.gallery.next_sample_at()
    }

    fn schedule_sample(&mut self) {
        let config = self.config.clone();
        let rand = &*self.rand;
        let when = next_sample_time(
            self.clock.wall(),
            &config.start,
            &config.end,
            &config.days,
            rand,
        );
        let _ = self.gallery.set_next_sample_at(when.unix_utc());
    }

    fn notify(&mut self) {
        let left = self.seconds_left().map(|v| v as i64);
        let key = (
            self.state.to_string(),
            left,
            self.error.clone(),
            self.pending.as_ref().map(|_| Notice::Pending),
        );
        if self.shown.as_ref() != Some(&key) {
            self.shown = Some(key);
            self.actions.changed();
        }
    }
}
