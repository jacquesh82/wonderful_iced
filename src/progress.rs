//! A progress bar or ring that eases to its value, or turns while the time
//! left is unknown.

use std::time::Instant;

use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, image, layout, mouse, renderer};
use iced::theme::palette::Extended;
use iced::{Border, Color, Element, Event, Length, Point, Rectangle, Size, window};

use crate::Catalog;
use crate::capture::{self, Kept};
use crate::motion::{self, Pace, Spring};
use crate::pixels::Pixels;

const FILL: Pace = Pace::new(420, 0.0);
/// One turn of the unknown mode, in seconds.
const TURN: f32 = 1.5;

/// Colors of a progress bar or ring.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub color: Color,
    /// The part not reached yet.
    pub track: Color,
}

impl Style {
    pub fn from_palette(p: &Extended) -> Self {
        Self {
            color: p.primary.base.color,
            track: p.background.base.text.scale_alpha(0.14),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Shape {
    Bar(Length),
    Ring(f32),
}

pub struct Progress {
    value: Option<f32>,
    shape: Shape,
    thickness: f32,
    color: Option<Color>,
    track: Option<Color>,
}

/// Progress from 0 to 1, or `None` while it is unknown.
pub fn progress(value: impl Into<Option<f32>>) -> Progress {
    Progress {
        value: value.into().map(|v| v.clamp(0.0, 1.0)),
        shape: Shape::Bar(Length::Fill),
        thickness: 6.0,
        color: None,
        track: None,
    }
}

impl Progress {
    /// A ring of this diameter instead of a bar.
    pub fn ring(mut self, diameter: f32) -> Self {
        self.shape = Shape::Ring(diameter.max(4.0));
        self
    }

    /// Width of the bar.
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.shape = Shape::Bar(width.into());
        self
    }

    pub fn thickness(mut self, thickness: f32) -> Self {
        self.thickness = thickness.max(1.0);
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Color of the part not reached yet.
    pub fn track(mut self, color: Color) -> Self {
        self.track = Some(color);
        self
    }
}

struct State {
    value: Spring,
    start: Instant,
    ring: Kept,
}

/// The part lit at a moment of the unknown mode: the head leaves first, the
/// tail catches up. Between 0 and 1, along the course.
fn lit(phase: f32) -> (f32, f32) {
    let ease = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    (ease((phase - 0.3) / 0.7), ease(phase / 0.7))
}

/// The arc of a ring that turns since `start`: it breathes on its way.
pub(crate) fn turning(now: Instant, start: Instant) -> (f32, f32) {
    if motion::reduced() {
        return (0.0, 0.3);
    }
    let turns = now.saturating_duration_since(start).as_secs_f32() / TURN;
    let (tail, head) = lit(turns.fract());
    (turns + tail * 0.8, turns + head * 0.8 + 0.06)
}

/// The `from`–`to` arc of a ring, in turns from the top, over its track.
pub(crate) fn ring(
    diameter: f32,
    thickness: f32,
    scale: f32,
    (from, to): (f32, f32),
    color: Color,
    track: Color,
) -> Pixels {
    use std::f32::consts::TAU;

    let middle = Point::new(diameter / 2.0, diameter / 2.0);
    let radius = (diameter - thickness) / 2.0;
    let on_circle = |turn: f32| {
        let (sin, cos) = (turn * TAU).sin_cos();
        Point::new(middle.x + radius * sin, middle.y - radius * cos)
    };
    let (start, end) = (on_circle(from), on_circle(to));
    let length = (to - from).clamp(0.0, 1.0);
    Pixels::paint(Size::new(diameter, diameter), scale, |p| {
        let to_circle = (p.distance(middle) - radius).abs();
        let cover = |distance: f32| ((thickness / 2.0 - distance) * scale + 0.5).clamp(0.0, 1.0);
        let turn = (p.x - middle.x).atan2(middle.y - p.y) / TAU;
        let within = (turn - from).rem_euclid(1.0) <= length;
        // Round ends.
        let distance = if within {
            to_circle
        } else {
            p.distance(start).min(p.distance(end))
        };
        let lit = if length > 0.0 { cover(distance) } else { 0.0 };
        let under = track.scale_alpha(cover(to_circle));
        let a = lit * color.a + under.a * (1.0 - lit * color.a);
        let share = lit * color.a / a.max(0.001);
        Color {
            a,
            ..crate::mix(under, color, share)
        }
    })
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer> for Progress
where
    Theme: Catalog,
    Renderer: image::Renderer<Handle = image::Handle>,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            value: Spring::rest(self.value.unwrap_or(0.0)),
            start: Instant::now(),
            ring: Kept::default(),
        })
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let to = self.value.unwrap_or(0.0);
        if state.value.target() != to {
            state.value.retarget(to, FILL.effective(), Instant::now());
        }
    }

    fn size(&self) -> Size<Length> {
        match self.shape {
            Shape::Bar(width) => Size::new(width, Length::Shrink),
            Shape::Ring(_) => Size::new(Length::Shrink, Length::Shrink),
        }
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        match self.shape {
            Shape::Bar(width) => layout::atomic(limits, width, self.thickness),
            Shape::Ring(diameter) => layout::atomic(limits, diameter, diameter),
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let bounds = layout.bounds();
            let turning = self.value.is_none() && !motion::reduced() && bounds.intersects(viewport);
            let easing = !tree.state.downcast_ref::<State>().value.done(*now);
            motion::next_frame(shell, easing, bounds, viewport);
            if turning {
                shell.request_redraw_at(*now + motion::AMBIENT);
            }
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let state = tree.state.downcast_ref::<State>();
        let now = Instant::now();
        let style = theme.progress();
        let color = self.color.unwrap_or(style.color);
        let track = self.track.unwrap_or(style.track);
        let turns = now.saturating_duration_since(state.start).as_secs_f32() / TURN;
        let still = motion::reduced();

        match self.shape {
            Shape::Bar(_) => {
                let (from, to) = match self.value {
                    Some(_) => (0.0, state.value.value(now).clamp(0.0, 1.0)),
                    None if still => (0.3, 0.7),
                    None => lit(turns.fract()),
                };
                let mut pill = |bounds: Rectangle, color: Color| {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds,
                            border: Border::default().rounded(bounds.height / 2.0),
                            ..Default::default()
                        },
                        color,
                    );
                };
                pill(bounds, track);
                if to > from {
                    // Never narrower than a dot, never out of the track.
                    let width = (bounds.width * (to - from)).max(bounds.height);
                    let x = (bounds.width * from).min(bounds.width - width).max(0.0);
                    pill(
                        Rectangle {
                            x: bounds.x + x,
                            width: width.min(bounds.width),
                            ..bounds
                        },
                        color,
                    );
                }
            }
            Shape::Ring(diameter) => {
                let (from, to) = match self.value {
                    Some(_) => (0.0, state.value.value(now).clamp(0.0, 1.0)),
                    None => turning(now, state.start),
                };
                let scale = capture::scale();
                let thickness = self.thickness.min(diameter / 2.0);
                let mut key = vec![diameter, thickness, scale, from, to];
                key.extend(color.into_linear());
                key.extend(track.into_linear());
                let handle = state.ring.get(&key, || {
                    ring(diameter, thickness, scale, (from, to), color, track)
                });
                capture::show(renderer, handle, bounds, clip, 1.0);
            }
        }
    }
}

impl<'a, Message, Theme, Renderer> From<Progress> for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: Catalog + 'a,
    Renderer: image::Renderer<Handle = image::Handle> + 'a,
{
    fn from(progress: Progress) -> Self {
        Element::new(progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unknown_mode_loops_without_a_jump() {
        assert_eq!(lit(0.0), (0.0, 0.0));
        assert_eq!(lit(1.0), (1.0, 1.0));
        for n in 0..=100 {
            let (tail, head) = lit(n as f32 / 100.0);
            assert!(tail <= head, "{n}");
        }
    }

    #[test]
    fn the_ring_fills_clockwise_from_the_top() {
        let quarter = ring(
            40.0,
            6.0,
            1.0,
            (0.0, 0.25),
            Color::WHITE,
            Color::TRANSPARENT,
        );
        let lit = |x, y| quarter.get(x, y)[3] > 200;
        // Top right only.
        assert!(lit(32, 8));
        assert!(!lit(32, 32) && !lit(8, 32) && !lit(8, 8));
        // Hollow.
        assert!(!lit(20, 20));
    }
}
