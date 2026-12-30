//! Exact spring (closed form, independent of the frame rate).
//!
//! Retargeted on the way, it keeps its position AND its velocity: a reversed
//! gesture never jumps. Bounce is adjustable; at zero it is critically damped.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static REDUCED: AtomicBool = AtomicBool::new(false);

/// Reduced motion, for every widget of the crate: they change state without
/// moving. The application sets it from the desktop's preference.
pub fn set_reduced(reduced: bool) {
    REDUCED.store(reduced, Ordering::Relaxed);
}

pub fn reduced() -> bool {
    REDUCED.load(Ordering::Relaxed)
}

/// Time between two frames of a motion that never ends: smooth, without taking
/// every frame of a fast screen, or of a screen that sets no limit.
pub(crate) const AMBIENT: Duration = Duration::from_millis(16);

/// Pace of a spring.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pace {
    /// Time to cover about 95 % of the way, without bounce.
    pub duration: Duration,
    /// 0: no overshoot; towards 1: keeps swinging for long.
    pub bounce: f32,
}

impl Pace {
    pub const fn new(millis: u64, bounce: f32) -> Self {
        Self {
            duration: Duration::from_millis(millis),
            bounce,
        }
    }

    /// The pace to use, reduced motion included.
    pub fn effective(self) -> Self {
        self.under(reduced())
    }

    fn under(self, reduced: bool) -> Self {
        if reduced { Self::new(0, 0.0) } else { self }
    }
}

/// Gap under which the spring has arrived (widgets animate values of the order
/// of one unit).
const PRECISION: f32 = 0.001;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    from: f32,
    to: f32,
    velocity: f32,
    start: Instant,
    pace: Pace,
}

impl Spring {
    /// A spring at rest.
    pub fn rest(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            velocity: 0.0,
            start: Instant::now(),
            pace: Pace::new(0, 0.0),
        }
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    fn omega(&self) -> f32 {
        4.75 / self.pace.duration.as_secs_f32().max(0.001)
    }

    /// Position and velocity (per second).
    pub fn sample(&self, now: Instant) -> (f32, f32) {
        if self.pace.duration.is_zero() {
            return (self.to, 0.0);
        }
        let omega = self.omega();
        let zeta = 1.0 - self.pace.bounce.clamp(0.0, 0.95);
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        let a = self.from - self.to;
        let decay = (-zeta * omega * t).exp();
        if zeta > 0.999 {
            let b = self.velocity + omega * a;
            return (
                self.to + (a + b * t) * decay,
                (b - omega * (a + b * t)) * decay,
            );
        }
        let damped = omega * (1.0 - zeta * zeta).sqrt();
        let b = (self.velocity + zeta * omega * a) / damped;
        let (sin, cos) = (damped * t).sin_cos();
        (
            self.to + (a * cos + b * sin) * decay,
            ((b * damped - zeta * omega * a) * cos - (a * damped + zeta * omega * b) * sin) * decay,
        )
    }

    pub fn value(&self, now: Instant) -> f32 {
        if self.done(now) {
            self.to
        } else {
            self.sample(now).0
        }
    }

    /// Arrived: close to the target, without the speed to leave it.
    pub fn done(&self, now: Instant) -> bool {
        let (x, v) = self.sample(now);
        (x - self.to).abs() < PRECISION && v.abs() < PRECISION * self.omega()
    }

    /// New target, with no break in position or velocity.
    pub fn retarget(&mut self, to: f32, pace: Pace, now: Instant) {
        let (from, velocity) = if self.done(now) {
            (self.to, 0.0)
        } else {
            self.sample(now)
        };
        *self = Self {
            from,
            to,
            velocity,
            start: now,
            pace,
        };
    }

    /// Shifts the whole course (digits repeat every ten).
    pub fn shift(&mut self, by: f32) {
        self.from += by;
        self.to += by;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &Spring, ms: u64) -> Instant {
        s.start + Duration::from_millis(ms)
    }

    fn launched(bounce: f32) -> Spring {
        let mut s = Spring::rest(0.0);
        s.retarget(1.0, Pace::new(200, bounce), Instant::now());
        s
    }

    #[test]
    fn a_reversal_keeps_position_and_velocity() {
        for bounce in [0.0, 0.3, 0.7] {
            let mut s = launched(bounce);
            let now = at(&s, 70);
            let before = s.sample(now);
            s.retarget(0.0, Pace::new(140, bounce), now);
            let after = s.sample(now);
            assert!((before.0 - after.0).abs() < 1e-5, "{bounce}");
            assert!((before.1 - after.1).abs() < 1e-3, "{bounce}");
        }
    }

    #[test]
    fn velocity_is_the_derivative_of_position() {
        for bounce in [0.0, 0.3, 0.7] {
            let s = launched(bounce);
            for ms in [20, 60, 120, 250] {
                let (a, b) = (s.sample(at(&s, ms - 1)).0, s.sample(at(&s, ms + 1)).0);
                let (_, v) = s.sample(at(&s, ms));
                assert!(((b - a) / 0.002 - v).abs() < 0.05, "{bounce} at {ms} ms");
            }
        }
    }

    #[test]
    fn only_bounce_overshoots() {
        let max = |bounce| {
            let s = launched(bounce);
            (0..1000)
                .map(|ms| s.sample(at(&s, ms)).0)
                .fold(0.0, f32::max)
        };
        assert!(max(0.0) <= 1.0);
        assert!(max(0.3) > 1.01);
    }

    #[test]
    fn the_spring_stops() {
        for bounce in [0.0, 0.3, 0.7] {
            let s = launched(bounce);
            assert!(!s.done(at(&s, 50)));
            assert!(s.done(at(&s, 3000)), "{bounce}");
            assert_eq!(s.value(at(&s, 3000)), 1.0);
        }
    }

    #[test]
    fn reduced_motion_is_immediate() {
        let mut s = Spring::rest(0.0);
        let now = Instant::now();
        s.retarget(1.0, Pace::new(200, 0.3).under(true), now);
        assert!(s.done(now));
        assert_eq!(s.value(now), 1.0);
    }
}
