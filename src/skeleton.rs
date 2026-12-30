//! A placeholder crossed by a gleam while content loads.
//!
//! Every skeleton of a window shares the same gleam: it crosses the page as a
//! single band, not each block on its own.

use std::sync::LazyLock;
use std::time::Instant;

use iced::advanced::widget::Tree;
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, renderer};
use iced::{
    Border, Color, Element, Event, Length, Radians, Rectangle, Size, border, gradient, window,
};

use crate::motion;

/// Speed of the gleam and distance between two of them, in logical pixels.
const SPEED: f32 = 900.0;
const EVERY: f32 = 1500.0;
const HALF_WIDTH: f32 = 220.0;

static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);

pub struct Skeleton {
    width: Length,
    height: Length,
    radius: border::Radius,
    color: Option<Color>,
}

pub fn skeleton(width: impl Into<Length>, height: impl Into<Length>) -> Skeleton {
    Skeleton {
        width: width.into(),
        height: height.into(),
        radius: 8.0.into(),
        color: None,
    }
}

impl Skeleton {
    pub fn radius(mut self, radius: impl Into<border::Radius>) -> Self {
        self.radius = radius.into();
        self
    }

    /// By default, the current text color.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
}

/// Strength of the gleam at `x`, from 0 to 1, `seconds` after the start.
fn gleam(x: f32, seconds: f32) -> f32 {
    let from_center = (x - seconds * SPEED).rem_euclid(EVERY) - EVERY / 2.0;
    let t = (1.0 - from_center.abs() / HALF_WIDTH).max(0.0);
    t * t * (3.0 - 2.0 * t)
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer> for Skeleton
where
    Renderer: iced::advanced::Renderer,
{
    fn size(&self) -> Size<Length> {
        Size::new(self.width, self.height)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, self.width, self.height)
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && !motion::reduced()
            && layout.bounds().intersects(viewport)
        {
            shell.request_redraw_at(*now + motion::AMBIENT);
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let color = self.color.unwrap_or(style.text_color);
        let seconds = EPOCH.elapsed().as_secs_f32();
        let shade = |x: f32| {
            let light = if motion::reduced() {
                0.0
            } else {
                gleam(x, seconds)
            };
            color.scale_alpha(0.09 + 0.17 * light)
        };
        // Eight stops is all a gradient holds; left to right.
        let mut sweep = gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2));
        for n in 0..8 {
            let t = n as f32 / 7.0;
            sweep = sweep.add_stop(t, shade(bounds.x + bounds.width * t));
        }
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: Border::default().rounded(self.radius),
                ..Default::default()
            },
            sweep,
        );
    }
}

impl<'a, Message, Theme, Renderer> From<Skeleton> for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    fn from(skeleton: Skeleton) -> Self {
        Element::new(skeleton)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gleam_moves_right_and_comes_back() {
        let brightest = |seconds: f32| {
            (0..EVERY as i32)
                .max_by(|a, b| gleam(*a as f32, seconds).total_cmp(&gleam(*b as f32, seconds)))
                .unwrap_or_default()
        };
        let (a, b) = (brightest(0.0), brightest(0.1));
        assert!((b - a - 90).abs() <= 2, "{a} {b}");
        assert!((gleam(300.0, 0.2) - gleam(300.0, 0.2 + EVERY / SPEED)).abs() < 0.01);
    }
}
