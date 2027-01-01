//! An elastic slider: it swells when held, and stretches when pulled past its
//! ends.

use std::ops::RangeInclusive;
use std::time::Instant;

use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, renderer};
use iced::theme::palette::Extended;
use iced::{Border, Color, Element, Event, Length, Point, Rectangle, Shadow, Size, Vector, window};

use crate::catalog::{Catalog, StyleFn};
use crate::mix;
use crate::motion::{self, Pace, Spring};
use crate::press::{Go, Press};

/// The knob follows the finger closely, and glides to a value set elsewhere.
const FOLLOW: Pace = Pace::new(60, 0.0);
const GLIDE: Pace = Pace::new(260, 0.0);
const SNAP_BACK: Pace = Pace::new(320, 0.45);
const HEIGHT: f32 = 26.0;
/// Knob radius at rest: the course stops this far from the ends.
const KNOB: f32 = 8.0;

/// Colors of a slider.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub track: Color,
    pub fill: Color,
    pub knob: Color,
    /// Keyboard focus ring.
    pub focus: Color,
}

impl Style {
    pub fn from_theme(theme: &iced::Theme) -> Self {
        Self::from_palette(theme.extended_palette())
    }

    /// The same, for any theme with such a palette.
    pub fn from_palette(p: &Extended) -> Self {
        let base = p.background.base;
        Self {
            track: mix(base.color, base.text, 0.25),
            fill: p.primary.base.color,
            knob: Color::WHITE,
            focus: p.primary.base.color,
        }
    }
}

pub struct Slider<'a, Message, Theme = iced::Theme> {
    range: RangeInclusive<f32>,
    value: f32,
    step: Option<f32>,
    on_change: Option<Box<dyn Fn(f32) -> Message + 'a>>,
    on_release: Option<Message>,
    width: Length,
    id: Option<Id>,
    style: Option<StyleFn<'a, Theme, Style>>,
}

/// A slider at `value`; disabled until [`Slider::on_change`] is given.
pub fn slider<'a, Message, Theme>(
    range: RangeInclusive<f32>,
    value: f32,
) -> Slider<'a, Message, Theme> {
    Slider {
        range,
        value,
        step: None,
        on_change: None,
        on_release: None,
        width: Length::Fill,
        id: None,
        style: None,
    }
}

impl<'a, Message, Theme> Slider<'a, Message, Theme> {
    pub fn on_change(mut self, f: impl Fn(f32) -> Message + 'a) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }

    /// Sent once the finger lets go, for work too heavy to follow it.
    pub fn on_release(mut self, message: Message) -> Self {
        self.on_release = Some(message);
        self
    }

    /// Values are multiples of `step`, from the start of the range.
    pub fn step(mut self, step: f32) -> Self {
        self.step = (step > 0.0).then_some(step);
        self
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    pub fn id(mut self, id: impl Into<Id>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn style(mut self, style: impl Fn(&Theme) -> Style + 'a) -> Self {
        self.style = Some(Box::new(style));
        self
    }

    fn span(&self) -> f32 {
        (self.range.end() - self.range.start()).max(f32::EPSILON)
    }

    /// Place of the value, from 0 to 1.
    fn share(&self) -> f32 {
        ((self.value - self.range.start()) / self.span()).clamp(0.0, 1.0)
    }

    /// The nearest value allowed.
    fn round(&self, value: f32) -> f32 {
        let start = *self.range.start();
        let value = match self.step {
            Some(step) => start + ((value - start) / step).round() * step,
            None => value,
        };
        value.clamp(start, *self.range.end())
    }

    fn at(&self, share: f32) -> f32 {
        self.round(self.range.start() + self.span() * share)
    }
}

/// How far the slider gives when pulled `beyond` its end: less and less, never
/// more than 16 px.
fn give(beyond: f32) -> f32 {
    16.0 * beyond / (beyond.abs() + 90.0)
}

struct State {
    share: Spring,
    /// Stretch past an end, in tens of pixels; negative on the left.
    pull: Spring,
    press: Press,
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer> for Slider<'_, Message, Theme>
where
    Theme: Catalog,
    Message: Clone,
    Renderer: iced::advanced::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            share: Spring::rest(self.share()),
            pull: Spring::rest(0.0),
            press: Press::new(),
        })
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let to = self.share();
        if state.share.target() != to {
            let pace = if state.press.pressed() { FOLLOW } else { GLIDE };
            state.share.retarget(to, pace.effective(), Instant::now());
        }
        if self.on_change.is_none() {
            state.press.disable();
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Shrink)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, self.width, HEIGHT)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.on_change.is_some() {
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
        let bounds = layout.bounds();
        if let Some(f) = &self.on_change {
            let held = state.press.pressed();
            state
                .press
                .update(event, cursor.is_over(bounds), true, now, shell);

            if state.press.pressed() {
                if let Some(p) = cursor.position() {
                    let course = (bounds.width - 2.0 * KNOB).max(1.0);
                    let x = p.x - bounds.x - KNOB;
                    let value = self.at((x / course).clamp(0.0, 1.0));
                    if value != self.value {
                        // Two moves may come before the next view.
                        self.value = value;
                        shell.publish(f(value));
                    }
                    let pull = give(x - x.clamp(0.0, course)) / 10.0;
                    if state.pull.target() != pull {
                        state.pull.retarget(pull, FOLLOW.effective(), now);
                    }
                }
            } else if held {
                state.pull.retarget(0.0, SNAP_BACK.effective(), now);
                if let Some(message) = &self.on_release {
                    shell.publish(message.clone());
                }
            }

            if let Some(go) = state.press.travel(event, shell) {
                let step = self.step.unwrap_or(self.span() / 20.0);
                let value = match go {
                    Go::Step(n) => self.round(self.value + step * f32::from(n)),
                    Go::First => self.at(0.0),
                    Go::Last => self.at(1.0),
                };
                if value != self.value {
                    self.value = value;
                    shell.publish(f(value));
                    if let Some(message) = &self.on_release {
                        shell.publish(message.clone());
                    }
                }
            }
        }
        let moving = !state.share.done(now) || !state.pull.done(now) || state.press.moving(now);
        motion::next_frame(shell, moving, layout.bounds(), viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if self.on_change.is_none() {
            mouse::Interaction::default()
        } else if tree.state.downcast_ref::<State>().press.pressed() {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Grab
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
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let now = Instant::now();
        let style = self
            .style
            .as_ref()
            .map_or_else(|| theme.slider(), |style| style(theme));
        let alpha = if self.on_change.is_some() { 1.0 } else { 0.45 };
        let bounds = layout.bounds();
        let held = state.press.value(now);
        let pull = state.pull.value(now) * 10.0;

        // Pulled, the track gets longer and thinner.
        let height = (6.0 + 4.0 * held) * (1.0 - pull.abs() / 50.0);
        let track = Rectangle {
            x: bounds.x + pull.min(0.0),
            y: bounds.center_y() - height / 2.0,
            width: bounds.width + pull.abs(),
            height,
        };
        let course = (bounds.width - 2.0 * KNOB).max(0.0);
        let center = Point::new(
            bounds.x + KNOB + course * state.share.value(now).clamp(0.0, 1.0) + pull,
            bounds.center_y(),
        );
        let mut pill = |bounds: Rectangle, border: Border, shadow: Shadow, color: Color| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: border.rounded(bounds.height / 2.0),
                    shadow,
                    ..Default::default()
                },
                color.scale_alpha(alpha),
            );
        };
        let none = (Border::default(), Shadow::default());
        pill(track, none.0, none.1, style.track);
        let filled = Rectangle {
            width: (center.x - track.x).max(height),
            ..track
        };
        pill(filled, none.0, none.1, style.fill);

        let radius = KNOB + 2.0 * held;
        let knob = Rectangle::new(
            center - Vector::new(radius, radius),
            Size::new(2.0 * radius, 2.0 * radius),
        );
        let hover = state.press.hover(now);
        if hover > 0.0 {
            let veil = style.fill.scale_alpha(0.25 * hover);
            pill(knob.expand(5.0 * hover), none.0, none.1, veil);
        }
        if state.press.focused() {
            let ring = Border::default().width(2.0).color(style.focus);
            pill(knob.expand(3.0), ring, none.1, Color::TRANSPARENT);
        }
        let shadow = Shadow {
            color: Color::BLACK.scale_alpha(0.3 * alpha),
            offset: Vector::new(0.0, 1.0),
            blur_radius: 4.0,
        };
        pill(knob, none.0, shadow, style.knob);
    }
}

impl<'a, Message, Theme, Renderer> From<Slider<'a, Message, Theme>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: Clone + 'a,
    Theme: Catalog + 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    fn from(slider: Slider<'a, Message, Theme>) -> Self {
        Element::new(slider)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::press::tests::{Dyn, down, key, moved, play, tree, up};
    use iced::advanced::widget::operation::Focusable;
    use iced::keyboard::key::Named;

    /// 100 px of course.
    const SIZE: Size = Size::new(100.0 + 2.0 * KNOB, HEIGHT);

    fn at(x: f32) -> Point {
        Point::new(KNOB + x, 12.0)
    }

    #[test]
    fn it_follows_the_finger_even_outside() {
        let mut s = slider(0.0..=10.0, 0.0)
            .step(1.0)
            .on_change(|v| v)
            .on_release(-1.0);
        let w: &mut Dyn<'_, f32, ()> = &mut s;
        let mut t = tree(w);
        let far = Point::new(500.0, 300.0);
        let sent = play(
            w,
            &mut t,
            &(),
            SIZE,
            &[
                (down(), at(32.0)),
                (moved(at(58.0)), at(58.0)),
                (moved(at(61.0)), at(61.0)),
                (moved(far), far),
                (up(), far),
                // Released: it no longer follows.
                (moved(at(10.0)), at(10.0)),
            ],
        );
        assert_eq!(sent, [3.0, 6.0, 10.0, -1.0]);
    }

    #[test]
    fn arrows_move_by_one_step() {
        let mut s = slider(0.0..=1.0, 0.5).step(0.25).on_change(|v| v);
        let w: &mut Dyn<'_, f32, ()> = &mut s;
        let mut t = tree(w);
        t.state.downcast_mut::<State>().press.focus();
        let right = || (key(Named::ArrowRight), at(0.0));
        let sent = play(w, &mut t, &(), SIZE, &[right(), right(), right()]);
        // The end stops it.
        assert_eq!(sent, [0.75, 1.0]);
        let press = |named| (key(named), at(0.0));
        let sent = play(
            w,
            &mut t,
            &(),
            SIZE,
            &[press(Named::Home), press(Named::Home), press(Named::End)],
        );
        assert_eq!(sent, [0.0, 1.0]);
    }

    #[test]
    fn it_gives_less_and_less() {
        assert_eq!(give(0.0), 0.0);
        assert!(give(20.0) > 2.0);
        assert!(give(40.0) - give(20.0) < give(20.0));
        assert!(give(1e6) <= 16.0);
        assert_eq!(give(-30.0), -give(30.0));
    }
}
