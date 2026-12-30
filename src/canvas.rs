//! A canvas cache that can be drawn on screen and captured.
//!
//! iced's `canvas::Cache` keeps a geometry for the renderer that made it, and
//! panics when another one meets it. That happens as soon as a cached canvas
//! goes through [`appear()`](crate::appear()), [`layer()`](crate::layer()) or
//! [`backdrop()`](crate::backdrop()) in a window drawn by the GPU: the screen
//! and the capture do not have the same renderer (see [`crate::capture`]).
//!
//! [`Cache`] keeps one geometry for each of the two, and takes the place of
//! iced's without any other change:
//!
//! ```
//! use iced::widget::canvas::{self, Geometry};
//! use iced::{Color, Point, Rectangle, Renderer, Theme, mouse};
//! use wonderful_iced::canvas::Cache;
//!
//! #[derive(Default)]
//! struct Dot {
//!     cache: Cache,
//! }
//!
//! impl<Message> canvas::Program<Message> for Dot {
//!     type State = ();
//!
//!     fn draw(
//!         &self,
//!         _state: &(),
//!         renderer: &Renderer,
//!         _theme: &Theme,
//!         bounds: Rectangle,
//!         _cursor: mouse::Cursor,
//!     ) -> Vec<Geometry> {
//!         vec![self.cache.draw(renderer, bounds.size(), |frame| {
//!             frame.fill_rectangle(Point::ORIGIN, frame.size(), Color::BLACK);
//!         })]
//!     }
//! }
//! ```
//!
//! Needs the crate's `canvas` feature.

use iced::advanced::graphics::geometry;
use iced::advanced::renderer::Headless;
use iced::widget::canvas;
use iced::{Rectangle, Size};

pub use iced::widget::canvas::Group;

/// Keeps the geometry of a canvas until its size changes or it is cleared,
/// like iced's `canvas::Cache`, for the screen and for captures.
pub struct Cache<Renderer = iced::Renderer>
where
    Renderer: geometry::Renderer,
{
    /// Drawn by the software renderer, the only one used for captures.
    software: canvas::Cache<Renderer>,
    /// Drawn by any other one.
    other: canvas::Cache<Renderer>,
}

impl<Renderer> Cache<Renderer>
where
    Renderer: geometry::Renderer + Headless,
{
    pub fn new() -> Self {
        Self {
            software: canvas::Cache::new(),
            other: canvas::Cache::new(),
        }
    }

    /// Caches that change together may share a [`Group`], and with it some of
    /// the renderer's storage.
    pub fn with_group(group: Group) -> Self {
        Self {
            software: canvas::Cache::with_group(group),
            other: canvas::Cache::with_group(group),
        }
    }

    /// Forgets the geometry: the next draw calls its closure again.
    pub fn clear(&self) {
        self.software.clear();
        self.other.clear();
    }

    /// The geometry kept for this size, or the one `draw_fn` makes.
    ///
    /// `draw_fn` runs once per renderer: twice in all when the canvas is both
    /// on screen and captured.
    pub fn draw(
        &self,
        renderer: &Renderer,
        size: Size,
        draw_fn: impl FnOnce(&mut geometry::Frame<Renderer>),
    ) -> Renderer::Geometry {
        self.of(renderer).draw(renderer, size, draw_fn)
    }

    /// Like [`draw`](Self::draw), within a clipping rectangle.
    pub fn draw_with_bounds(
        &self,
        renderer: &Renderer,
        bounds: Rectangle,
        draw_fn: impl FnOnce(&mut geometry::Frame<Renderer>),
    ) -> Renderer::Geometry {
        self.of(renderer)
            .draw_with_bounds(renderer, bounds, draw_fn)
    }

    fn of(&self, renderer: &Renderer) -> &canvas::Cache<Renderer> {
        if renderer.name() == "tiny-skia" {
            &self.software
        } else {
            &self.other
        }
    }
}

impl<Renderer> Default for Cache<Renderer>
where
    Renderer: geometry::Renderer + Headless,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<Renderer> std::fmt::Debug for Cache<Renderer>
where
    Renderer: geometry::Renderer,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cache").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::tests::renderer as software;
    use iced::advanced::Renderer as _;
    use iced::advanced::graphics::geometry::Renderer as _;
    use iced::futures::executor::block_on;
    use iced::{Color, Font, Point, Renderer};
    use std::cell::Cell;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    const SIDE: Size = Size::new(8.0, 8.0);
    const RED: Color = Color::from_rgb(1.0, 0.0, 0.0);

    /// The GPU renderer, if this machine has one (a software driver will do).
    /// `WONDERFUL_GPU=1` makes it mandatory.
    fn gpu() -> Option<Renderer> {
        let new = <Renderer as Headless>::new(Font::DEFAULT, 16.0.into(), Some("wgpu"));
        let found = block_on(new);
        assert!(
            found.is_some() || std::env::var_os("WONDERFUL_GPU").is_none(),
            "no GPU renderer"
        );
        found
    }

    /// First pixel of what `make` draws.
    fn pixel(
        renderer: &mut Renderer,
        make: impl FnOnce(&Renderer) -> <Renderer as geometry::Renderer>::Geometry,
    ) -> [u8; 4] {
        renderer.reset(Rectangle::with_size(SIDE));
        let drawn = make(renderer);
        renderer.with_layer(Rectangle::with_size(SIDE), |r| r.draw_geometry(drawn));
        let bytes = renderer.screenshot(Size::new(8, 8), 1.0, Color::BLACK);
        bytes[..4].try_into().expect("a pixel")
    }

    #[test]
    fn iced_alone_panics_when_the_renderer_changes() {
        // The day this fails, iced's own cache is enough.
        let Some(mut gpu) = gpu() else { return };
        let cache = canvas::Cache::<Renderer>::new();
        let mut software = software();
        pixel(&mut gpu, |r| cache.draw(r, SIDE, |_| {}));
        let met = catch_unwind(AssertUnwindSafe(|| {
            pixel(&mut software, |r| cache.draw(r, SIDE, |_| {}))
        }));
        assert!(met.is_err());
    }

    #[test]
    fn draws_on_both_renderers_and_once_on_each() {
        let Some(mut gpu) = gpu() else { return };
        let mut software = software();
        let cache = Cache::<Renderer>::new();
        let drawn = Cell::new(0);
        let red = |frame: &mut geometry::Frame<Renderer>| {
            drawn.set(drawn.get() + 1);
            frame.fill_rectangle(Point::ORIGIN, SIDE, RED);
        };
        for round in 1..=2 {
            for _ in 0..3 {
                assert_eq!(
                    pixel(&mut gpu, |r| cache.draw(r, SIDE, red)),
                    [255, 0, 0, 255]
                );
                assert_eq!(
                    pixel(&mut software, |r| cache.draw(r, SIDE, red)),
                    [255, 0, 0, 255]
                );
            }
            assert_eq!(drawn.get(), 2 * round);
            // Emptied, a cache still remembers which renderer it served.
            cache.clear();
        }
    }

    #[test]
    fn draws_again_when_the_size_changes_or_after_clear() {
        let software = software();
        let cache = Cache::<Renderer>::default();
        let drawn = Cell::new(0);
        let draw = |size| {
            let _ = cache.draw(&software, size, |_| drawn.set(drawn.get() + 1));
        };
        draw(SIDE);
        draw(SIDE);
        assert_eq!(drawn.get(), 1);
        draw(Size::new(9.0, 8.0));
        assert_eq!(drawn.get(), 2);
        cache.clear();
        draw(Size::new(9.0, 8.0));
        assert_eq!(drawn.get(), 3);
    }
}
