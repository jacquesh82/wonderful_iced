//! Animated widgets for [iced](https://iced.rs).
//!
//! They sit next to iced's own widgets and replace none of them. Each one keeps
//! its motion in its own widget state and asks for its own frames: no message
//! per frame, no subscription to run, and nothing is redrawn at rest. Colors
//! come from the application's iced theme, or from the caller.
//!
//! - [`switch`]: a switch whose knob stretches while pressed;
//! - [`number`]: a number whose digits roll to their new value;
//! - [`halo`]: a hover and press veil that fades around any content;
//! - [`motion`]: the spring behind them, and reduced motion.
//!
//! See them all: `cargo run --example demo`.

pub mod halo;
pub mod motion;
pub mod number;
pub mod switch;

pub use halo::{Halo, halo};
pub use number::{Number, number};
pub use switch::{Switch, switch};

use iced::Color;

/// Blends two colors, `t` going from 0 (`a`) to 1 (`b`).
fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let m = |x: f32, y: f32| x + (y - x) * t;
    Color {
        r: m(a.r, b.r),
        g: m(a.g, b.g),
        b: m(a.b, b.b),
        a: m(a.a, b.a),
    }
}
