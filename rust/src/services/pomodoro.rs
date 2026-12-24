//! Ciclo Pomodoro sin interfaz, espejo de `services/pomodoro.py`.

use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Work,
    Short,
    Long,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Phase::Work => "Enfoque",
            Phase::Short => "Descanso",
            Phase::Long => "Descanso largo",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Conf {
    pub work: i64,
    pub short: i64,
    pub long: i64,
    pub every: i64,
    pub auto: bool,
}

impl Default for Conf {
    fn default() -> Self {
        Self {
            work: 25,
            short: 5,
            long: 15,
            every: 4,
            auto: true,
        }
    }
}

/// Temporizador con reloj inyectado para no depender del reloj del sistema en las pruebas.
pub struct Pomodoro {
    pub conf: Conf,
    pub phase: Phase,
    pub running: bool,
    pub done: i64,
    pub active: bool,
    end: Instant,
    remaining: f64,
}

impl Pomodoro {
    pub fn new(conf: Conf) -> Self {
        let remaining = Self::minutes(&conf, Phase::Work);
        Self {
            conf,
            phase: Phase::Work,
            running: false,
            done: 0,
            active: false,
            end: Instant::now(),
            remaining,
        }
    }

    fn minutes(conf: &Conf, phase: Phase) -> f64 {
        let mins = match phase {
            Phase::Work => conf.work,
            Phase::Short => conf.short,
            Phase::Long => conf.long,
        };
        mins.max(1) as f64 * 60.0
    }

    pub fn length(&self, phase: Phase) -> f64 {
        Self::minutes(&self.conf, phase)
    }

    /// Segundos que faltan; nunca negativo (el original usa `max(0, …)`).
    pub fn left(&self, now: Instant) -> f64 {
        if self.running {
            (self.end.saturating_duration_since(now)).as_secs_f64()
        } else {
            self.remaining
        }
    }

    pub fn start(&mut self, now: Instant) {
        if !self.running {
            self.end = now + Duration::from_secs_f64(self.remaining.max(0.0));
            self.running = true;
            self.active = true;
        }
    }

    pub fn pause(&mut self, now: Instant) {
        if self.running {
            self.remaining = self.left(now);
            self.running = false;
        }
    }

    pub fn toggle(&mut self, now: Instant) {
        if self.running {
            self.pause(now);
        } else {
            self.start(now);
        }
    }

    /// Cambia los tiempos (acotados); si no hay ciclo en marcha, la fase actual toma la nueva duración.
    pub fn set_conf(&mut self, mut conf: Conf) {
        conf.work = conf.work.clamp(1, 180);
        conf.short = conf.short.clamp(1, 60);
        conf.long = conf.long.clamp(1, 120);
        conf.every = conf.every.clamp(1, 12);
        self.conf = conf;
        if !self.active {
            self.reset();
        }
    }

    pub fn reset(&mut self) {
        self.phase = Phase::Work;
        self.running = false;
        self.done = 0;
        self.active = false;
        self.remaining = self.length(Phase::Work);
    }

    /// Avanza de fase. Devuelve la fase previa, que es la que ha terminado.
    pub fn skip(&mut self, now: Instant) -> Option<Phase> {
        self.advance(now)
    }

    /// Solo avanza si el temporizador ha expirado.
    pub fn tick(&mut self, now: Instant) -> Option<Phase> {
        if self.running && now >= self.end {
            self.advance(now)
        } else {
            None
        }
    }

    fn advance(&mut self, now: Instant) -> Option<Phase> {
        let prev = self.phase;
        let was_running = self.running;
        let every = self.conf.every.max(1);
        let next = if prev == Phase::Work {
            self.done += 1;
            if self.done % every == 0 {
                Phase::Long
            } else {
                Phase::Short
            }
        } else {
            if prev == Phase::Long {
                self.done = 0;
            }
            Phase::Work
        };
        self.phase = next;
        self.running = false;
        self.remaining = self.length(next);
        if self.conf.auto && (was_running || prev == Phase::Work) {
            self.start(now);
        }
        Some(prev)
    }

    pub fn cycle_text(&self) -> String {
        let every = self.conf.every.max(1);
        let n = if self.phase == Phase::Long {
            every
        } else {
            self.done % every + if self.phase == Phase::Work { 1 } else { 0 }
        };
        format!("Sesión {n} de {every}")
    }
}

#[cfg(test)]
mod conf_tests {
    use super::*;

    #[test]
    fn ajustes_acotados() {
        let mut p = Pomodoro::new(Conf::default());
        p.set_conf(Conf { work: 0, short: 99, long: 30, every: 40, auto: false });
        assert_eq!((p.conf.work, p.conf.short, p.conf.long, p.conf.every), (1, 60, 30, 12));
        assert_eq!(p.length(Phase::Work), 60.0);
    }
}
