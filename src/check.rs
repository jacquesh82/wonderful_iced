//! A checkbox whose tick draws itself.

use std::time::Instant;

use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, image, layout, mouse, renderer};
use iced::{Border, Color, Element, Event, Length, Point, Rectangle, Size, Theme, window};

use crate::capture::{self, Kept};
use crate::mix;
use crate::motion::{self, Pace, Spring};
use crate::pixels::{self, Pixels};
use crate::press::Press;

const DRAW: Pace = Pace::new(260, 0.0);
const ERASE: Pace = Pace::new(140, 0.0);

/// Colors of a checkbox.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub border: Color,
    /// Fill once checked; also the keyboard focus ring.
    pub fill: Color,
    pub tick: Color,
}

impl Style {
    pub fn from_theme(theme: &Theme) -> Self {
        let p = theme.extended_palette();
        let base = p.background.base;
        Self {
            border: mix(base.color, base.text, 0.5),
            fill: p.primary.base.color,
            tick: p.primary.base.text,
        }
    }
}

pub struct Check<'a, Message> {
    on: bool,
    on_toggle: Option<Box<dyn Fn(bool) -> Message + 'a>>,
    size: f32,
    id: Option<Id>,
    style: Box<dyn Fn(&Theme) -> Style + 'a>,
}

/// A checkbox in the `on` state; disabled until [`Check::on_toggle`] is given.
pub fn check<'a, Message>(on: bool) -> Check<'a, Message> {
    Check {
        on,
        on_toggle: None,
        size: 20.0,
        id: None,
        style: Box::new(Style::from_theme),
    }
}

impl<'a, Message> Check<'a, Message> {
    pub fn on_toggle(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_toggle = Some(Box::new(f));
        self
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size.max(8.0);
        self
    }

    pub fn id(mut self, id: impl Into<Id>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn style(mut self, style: impl Fn(&Theme) -> Style + 'a) -> Self {
        self.style = Box::new(style);
        self
    }
}

struct State {
    drawn: Spring,
    press: Press,
    tick: Kept,
}

fn place(on: bool) -> f32 {
    if on { 1.0 } else { 0.0 }
}

/// The first `progress` of the tick, in a square of side `side`.
fn tick(side: f32, scale: f32, progress: f32, color: Color) -> Pixels {
    let at = |x: f32, y: f32| Point::new(x * side, y * side);
    let (start, turn, end) = (at(0.26, 0.53), at(0.43, 0.70), at(0.75, 0.33));
    let (down, up) = (start.distance(turn), turn.distance(end));
    let length = progress.clamp(0.0, 1.0) * (down + up);
    let first = start + (turn - start) * (length / down).min(1.0);
    let second = turn + (end - turn) * ((length - down) / up).clamp(0.0, 1.0);
    let half = side * 0.055;
    Pixels::paint(Size::new(side, side), scale, |p| {
        let mut distance = pixels::to_segment(p, start, first);
        if length > down {
            distance = distance.min(pixels::to_segment(p, turn, second));
        }
        color.scale_alpha(((half - distance) * scale + 0.5).clamp(0.0, 1.0))
    })
}

impl<Message, Renderer> Widget<Message, Theme, Renderer> for Check<'_, Message>
where
    Renderer: image::Renderer<Handle = image::Handle>,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            drawn: Spring::rest(place(self.on)),
            press: Press::new(),
            tick: Kept::default(),
        })
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let to = place(self.on);
        if state.drawn.target() != to {
            let pace = if self.on { DRAW } else { ERASE };
            state.drawn.retarget(to, pace.effective(), Instant::now());
        }
        if self.on_toggle.is_none() {
            state.press.disable();
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, self.size, self.size)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.on_toggle.is_some() {
            operation.focusable(
                self.id.as_ref(),
                layout.bounds(),
                &mut tree.state.downcast_mut::<State>().press,
            );
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let now = match event {
            Event::Window(window::Event::RedrawRequested(now)) => *now,
            _ => Instant::now(),
        };
        let over = cursor.is_over(layout.bounds());
        let enabled = self.on_toggle.is_some();
        if state
            .press
            .update(event, over, enabled, now, shell)
            .is_some()
            && let Some(f) = &self.on_toggle
        {
            shell.publish(f(!self.on));
        }
        let moving = !state.drawn.done(now) || state.press.moving(now);
        motion::next_frame(shell, moving, layout.bounds(), viewport);
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if self.on_toggle.is_some() && cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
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
        let state = tree.state.downcast_ref::<State>();
        let now = Instant::now();
        let drawn = state.drawn.value(now).clamp(0.0, 1.0);
        let style = (self.style)(theme);
        let alpha = if self.on_toggle.is_some() { 1.0 } else { 0.45 };
        let bounds = layout.bounds();
        // The box gives a little under the finger.
        let square = bounds.shrink(self.size * 0.06 * state.press.value(now));
        let radius = self.size * 0.28;

        if state.press.focused() {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: bounds.expand(3.0),
                    border: Border::default()
                        .rounded(radius + 3.0)
                        .width(2.0)
                        .color(style.fill),
                    ..Default::default()
                },
                Color::TRANSPARENT,
            );
        }
        // The fill is there before the tick is half drawn.
        let fill = (drawn * 2.0).min(1.0);
        renderer.fill_quad(
            renderer::Quad {
                bounds: square,
                border: Border::default()
                    .rounded(radius)
                    .width(1.5)
                    .color(mix(style.border, style.fill, fill).scale_alpha(alpha)),
                ..Default::default()
            },
            style.fill.scale_alpha(fill * alpha),
        );
        if drawn > 0.01
            && let Some(clip) = bounds.intersection(viewport)
        {
            let scale = capture::scale();
            let [r, g, b, a] = style.tick.into_linear();
            let key = [self.size, scale, drawn, r, g, b, a];
            let handle = state
                .tick
                .get(&key, || tick(self.size, scale, drawn, style.tick));
            capture::show(renderer, handle, square, clip, alpha);
        }
    }
}

impl<'a, Message, Renderer> From<Check<'a, Message>> for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Renderer: image::Renderer<Handle = image::Handle> + 'a,
{
    fn from(check: Check<'a, Message>) -> Self {
        Element::new(check)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tick_grows_along_its_stroke() {
        let ink = |progress: f32| {
            let pixels = tick(20.0, 2.0, progress, Color::WHITE);
            (0..40)
                .flat_map(|y| (0..40).map(move |x| (x, y)))
                .map(|(x, y)| u32::from(pixels.get(x, y)[3]))
                .sum::<u32>()
        };
        let steps: Vec<u32> = [0.1, 0.3, 0.6, 1.0].into_iter().map(ink).collect();
        assert!(steps.is_sorted_by(|a, b| a < b), "{steps:?}");
        // Halfway, the long branch has barely started.
        let half = tick(20.0, 2.0, 0.4, Color::WHITE);
        assert_eq!(half.get(29, 14)[3], 0);
        assert!(tick(20.0, 2.0, 1.0, Color::WHITE).get(29, 14)[3] > 200);
    }
}
