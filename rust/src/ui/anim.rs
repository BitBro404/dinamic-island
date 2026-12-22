//! Resorte de tamaño y posición: un tic de 16 ms solo mientras quede movimiento.

use crate::ui::style::H;

#[derive(Debug, Clone, PartialEq)]
pub struct Spring {
    pub cur: [f64; 2],
    pub target: [i32; 2],
    pub vel: [f64; 2],
    /// Desfase mientras se arrastra; vuelve a cero con el mismo resorte.
    pub poff: [f64; 2],
    pub pvel: [f64; 2],
}

impl Default for Spring {
    fn default() -> Self {
        Self::new(130, H)
    }
}

impl Spring {
    pub fn new(w: i32, h: i32) -> Self {
        Self {
            cur: [w as f64, h as f64],
            target: [w, h],
            vel: [0.0, 0.0],
            poff: [0.0, 0.0],
            pvel: [0.0, 0.0],
        }
    }

    pub fn kick_to(&mut self, target: (i32, i32)) {
        self.target = [target.0.max(1), target.1.max(1)];
    }

    /// SÍ mientras quede animación; `false` permite soltar el timeout y no quemar CPU en reposo.
    pub fn step(&mut self) -> bool {
        let mut moviendo = false;
        for i in 0..2 {
            let d = self.target[i] as f64 - self.cur[i];
            self.vel[i] = self.vel[i] * 0.66 + d * 0.15;
            self.cur[i] += self.vel[i];
            self.pvel[i] = self.pvel[i] * 0.66 - self.poff[i] * 0.15;
            self.poff[i] += self.pvel[i];
            if d.abs() > 0.5
                || self.vel[i].abs() > 0.5
                || self.poff[i].abs() > 0.5
                || self.pvel[i].abs() > 0.5
            {
                moviendo = true;
            }
        }
        if !moviendo {
            self.cur = [self.target[0] as f64, self.target[1] as f64];
            self.vel = [0.0, 0.0];
            self.poff = [0.0, 0.0];
            self.pvel = [0.0, 0.0];
        }
        moviendo
    }

    pub fn size(&self) -> (i32, i32) {
        (
            self.cur[0].round().max(1.0) as i32,
            self.cur[1].round().max(1.0) as i32,
        )
    }
}
