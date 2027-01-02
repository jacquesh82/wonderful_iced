//! Animated widgets for [iced](https://iced.rs).
//!
//! They sit next to iced's own widgets and replace none of them. Each one keeps
//! its motion in its own widget state and asks for its own frames: no message
//! per frame, no subscription to run, and nothing is redrawn at rest. Colors
//! come from the application's iced theme, or from the caller.
//!
//! Controls:
//! - [`button()`]: a button that tells how its action is going;
//! - [`switch()`]: a switch whose knob stretches while pressed;
//! - [`check()`]: a checkbox whose tick draws itself;
//! - [`segmented()`]: a choice whose pill slides like a drop;
//! - [`select()`]: a choice out of a list that opens;
//! - [`slider()`]: an elastic slider;
//! - [`progress()`]: a bar or a ring, for a known or unknown time.
//!
//! Content:
//! - [`number()`]: a number whose digits roll to their new value;
//! - [`collapse()`]: a section that unfolds;
//! - [`skeleton()`]: a placeholder crossed by a gleam;
//! - [`halo()`]: a hover and press veil that fades around any content;
//! - [`list()`]: rows that slide to their new place;
//! - [`switcher()`]: a content that gives way to another.
//!
//! Over the page:
//! - [`modal()`]: a dialog, or a panel along an edge;
//! - [`toasts()`]: messages that come, wait, and leave;
//! - [`popover()`]: a block that opens next to an element;
//! - [`menu()`]: commands that open next to an element;
//! - [`tooltip()`]: a few words, while the pointer rests on an element.
//!
//! What iced alone does not do, with either of its renderers (see
//! [`capture`]):
//! - [`appear()`] and [`layer()`]: a whole block that fades, blurs and grows;
//! - [`backdrop()`] and [`glass()`]: a pane that bends what is behind it.
//!
//! With the `wgpu` feature, the graphics card computes the glass in the windows
//! it draws.
//!
//! Themes:
//! - [`themes`]: seven ready-made ones, with the materials of their surfaces;
//! - [`Catalog`]: what the controls ask of a theme type of your own;
//! - `kthemes`, with the feature of that name: the theme of the Kinesis
//!   desktop, followed as it changes.
//!
//! [`motion`] holds the spring behind them, and reduced motion.
//!
//! See them all: `cargo run --release --example demo`.

mod anchor;
pub mod button;
#[cfg(feature = "canvas")]
pub mod canvas;
pub mod capture;
pub mod catalog;
pub mod check;
pub mod collapse;
pub mod glass;
#[cfg(feature = "wgpu")]
mod gpu;
pub mod halo;
mod keyed;
#[cfg(feature = "kthemes")]
pub mod kthemes;
pub mod layer;
pub mod list;
pub mod menu;
pub mod modal;
pub mod motion;
pub mod number;
mod opener;
mod pixels;
pub mod popover;
mod press;
pub mod progress;
mod rows;
pub mod segmented;
pub mod select;
pub mod skeleton;
pub mod slider;
mod surface;
pub mod switch;
pub mod switcher;
pub mod themes;
pub mod toast;
pub mod tooltip;

pub use button::{Button, button};
pub use catalog::Catalog;
pub use check::{Check, check};
pub use collapse::{Collapse, collapse};
pub use glass::{Backdrop, Glass, backdrop, glass};
pub use halo::{Halo, halo};
pub use layer::{Layer, Look, appear, layer};
pub use list::{List, list};
pub use menu::{Menu, menu};
pub use modal::{Modal, modal};
pub use number::{Number, number};
pub use popover::{Popover, popover};
pub use progress::{Progress, progress};
pub use segmented::{Segmented, segmented};
pub use select::{Select, select};
pub use skeleton::{Skeleton, skeleton};
pub use slider::{Slider, slider};
pub use switch::{Switch, switch};
pub use switcher::{Switcher, switcher};
pub use toast::{Toast, Toasts, toast, toasts};
pub use tooltip::{Tooltip, tooltip};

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
